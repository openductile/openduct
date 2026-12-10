// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A CAN interface through Linux's SocketCAN: one raw socket that reads and writes classic and CAN FD frames, with
//! the kernel's own filters set from `ids`.

use std::io::ErrorKind;
use std::time::Duration;

use socketcan::id::FdFlags;
use socketcan::tokio::CanFdSocket;
use socketcan::{
    CanAnyFrame, CanDataFrame, CanFdFrame, CanFilter, EmbeddedFrame, ExtendedId, Frame as _, Id as CanId,
    SocketOptions, StandardId,
};

use super::frame::{Filter, Frame, Id};

/// `ENETDOWN`: the interface is down.
const NETWORK_DOWN: i32 = 100;
/// `ENOBUFS`: the interface's queue is full; it takes more once frames have gone.
const NO_BUFFERS: i32 = 105;
/// `ENODEV`/`ENXIO`: no such interface.
const NO_DEVICE: [i32; 2] = [19, 6];
/// `EAFNOSUPPORT`: the kernel has no SocketCAN.
const NO_CAN: i32 = 97;

#[derive(Debug)]
pub(crate) struct Bus {
    socket: CanFdSocket,
    interface: String,
}

fn opened(interface: &str, e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) if NO_DEVICE.contains(&code) => format!("there is no CAN interface {interface}"),
        Some(NO_CAN) => {
            "this machine's kernel has no SocketCAN (load its modules: modprobe can_raw)".to_owned()
        }
        _ if e.kind() == ErrorKind::NotFound => format!("there is no CAN interface {interface}"),
        _ => format!("cannot open the CAN interface {interface}: {e}"),
    }
}

impl Bus {
    /// Open `interface`; with `filters`, the kernel passes on only the frames they match.
    pub(crate) fn open(interface: &str, filters: &[Filter]) -> Result<Self, String> {
        let socket = CanFdSocket::open(interface).map_err(|e| opened(interface, &e))?;
        if !filters.is_empty() {
            let kernel: Vec<CanFilter> = filters
                .iter()
                .map(|f| {
                    let (id, mask) = f.kernel();
                    CanFilter::new(id, mask)
                })
                .collect();
            socket
                .set_filters(&kernel)
                .map_err(|e| format!("cannot set the filters on {interface}: {e}"))?;
        }
        Ok(Self {
            socket,
            interface: interface.to_owned(),
        })
    }

    fn failed(&self, doing: &str, e: &std::io::Error) -> String {
        match e.raw_os_error() {
            Some(NETWORK_DOWN) => format!("the CAN interface {} is down", self.interface),
            _ => format!("{doing} {} failed: {e}", self.interface),
        }
    }

    /// The next frame, waiting for one; error frames are not asked for, so none come.
    pub(crate) async fn read(&self) -> Result<Option<Frame>, String> {
        let frame = self
            .socket
            .read_frame()
            .await
            .map_err(|e| self.failed("reading", &e))?;
        Ok(convert(&frame))
    }

    /// A frame already arrived, without waiting.
    pub(crate) fn try_read(&self) -> Result<Option<Option<Frame>>, String> {
        match self.socket.try_read_frame() {
            Ok(frame) => Ok(Some(convert(&frame))),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(self.failed("reading", &e)),
        }
    }

    /// Write `frame`, waiting while the interface's queue is full, up to `wait`. The outer error stops the
    /// pipeline; the inner one is this frame refused (a CAN FD frame on an interface that is not, say).
    pub(crate) async fn write(&self, frame: &Frame, wait: Duration) -> Result<Result<(), String>, String> {
        let id: CanId = if frame.id.extended {
            match ExtendedId::new(frame.id.id) {
                Some(id) => id.into(),
                None => return Ok(Err(format!("{} is not an extended id", frame.id.shown()))),
            }
        } else {
            match u16::try_from(frame.id.id).ok().and_then(StandardId::new) {
                Some(id) => id.into(),
                None => return Ok(Err(format!("{} is not a standard id", frame.id.shown()))),
            }
        };
        let any: CanAnyFrame = if frame.fd {
            let flags = if frame.brs { FdFlags::BRS } else { FdFlags::empty() };
            match CanFdFrame::with_flags(id, &frame.data, flags) {
                Some(f) => f.into(),
                None => {
                    return Ok(Err(format!(
                        "{} bytes do not make a CAN FD frame",
                        frame.data.len()
                    )));
                }
            }
        } else {
            match CanDataFrame::new(id, &frame.data) {
                Some(f) => f.into(),
                None => {
                    return Ok(Err(format!(
                        "{} bytes do not make a classic CAN frame",
                        frame.data.len()
                    )));
                }
            }
        };
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            match self.socket.write_frame(&any).await {
                Ok(()) => return Ok(Ok(())),
                Err(e) if e.raw_os_error() == Some(NO_BUFFERS) => {
                    if tokio::time::Instant::now() >= deadline {
                        return Err(format!(
                            "the CAN interface {} took no frame for {wait:?}: is anything on the bus acknowledging \
                             them?",
                            self.interface
                        ));
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Err(e) if e.kind() == ErrorKind::InvalidInput => {
                    return Ok(Err(format!(
                        "the CAN interface {} refused the frame (a CAN FD frame where the interface is not set up \
                         for CAN FD?): {e}",
                        self.interface
                    )));
                }
                Err(e) => return Err(self.failed("writing to", &e)),
            }
        }
    }
}

/// A frame as OpenDuct carries it; `None` for an error frame.
fn convert(frame: &CanAnyFrame) -> Option<Frame> {
    let id = |extended: bool, raw: u32| Id { id: raw, extended };
    Some(match frame {
        CanAnyFrame::Normal(f) => Frame {
            id: id(f.is_extended(), f.raw_id()),
            remote: false,
            fd: false,
            brs: false,
            data: f.data().to_vec(),
        },
        CanAnyFrame::Remote(f) => Frame {
            id: id(f.is_extended(), f.raw_id()),
            remote: true,
            fd: false,
            brs: false,
            data: Vec::new(),
        },
        CanAnyFrame::Fd(f) => Frame {
            id: id(f.is_extended(), f.raw_id()),
            remote: false,
            fd: true,
            brs: f.is_brs(),
            data: f.data().to_vec(),
        },
        CanAnyFrame::Error(_) => return None,
    })
}
