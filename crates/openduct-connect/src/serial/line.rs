// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A serial line: its settings (port, baud, data bits, parity, stop bits, flow control), as the `serial` connector
//! and Modbus RTU take them, and the port opened with them. The port is put in raw mode: bytes pass as they are,
//! with no echo and no line editing.

use std::time::Duration;

/// The settings that describe a serial line.
pub(crate) const LINE_SETTINGS: &[&str] =
    &["port", "baud", "data_bits", "parity", "stop_bits", "flow_control"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parity {
    None,
    Even,
    Odd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    None,
    /// RTS/CTS.
    Hardware,
    /// XON/XOFF.
    Software,
}

/// A serial line, as set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub path: String,
    pub baud: u32,
    pub data_bits: u8,
    pub parity: Parity,
    pub stop_bits: u8,
    pub flow: Flow,
}

impl Line {
    /// Its settings from `values`, each reported at `at(name)`; `port` from `path` when it is given there instead.
    pub(crate) fn read(
        values: &[(String, String)],
        at: &dyn Fn(&str) -> String,
        path: Option<String>,
        default_parity: Parity,
    ) -> Result<Self, String> {
        let get = |name: &str| {
            values
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.trim().to_owned())
        };
        let path = match (path, get("port")) {
            (Some(_), Some(_)) => {
                return Err(format!("{}: is given by the url already", at("port")));
            }
            (Some(p), None) | (None, Some(p)) => p,
            (None, None) => {
                return Err(format!(
                    "{}: is required: the serial device, such as /dev/ttyUSB0",
                    at("port")
                ));
            }
        };
        if !path.starts_with("/dev/") || path.contains("/../") || path.contains('\0') {
            return Err(format!(
                "{}: is a serial device under /dev, such as /dev/ttyUSB0 or /dev/serial/by-id/..., not {path:?}",
                at("port")
            ));
        }
        let baud = match get("baud") {
            None => 9_600,
            Some(b) => b
                .parse::<u32>()
                .ok()
                .filter(|b| (50..=4_000_000).contains(b))
                .ok_or_else(|| {
                    format!(
                        "{}: is a speed in bits a second, such as 9600 or 115200",
                        at("baud")
                    )
                })?,
        };
        let data_bits = match get("data_bits").as_deref() {
            None | Some("8") => 8,
            Some("7") => 7,
            Some("6") => 6,
            Some("5") => 5,
            Some(other) => return Err(format!("{}: is 5, 6, 7 or 8, not {other:?}", at("data_bits"))),
        };
        let parity = match get("parity").as_deref() {
            None => default_parity,
            Some("none") => Parity::None,
            Some("even") => Parity::Even,
            Some("odd") => Parity::Odd,
            Some(other) => return Err(format!("{}: is none, even or odd, not {other:?}", at("parity"))),
        };
        let stop_bits = match get("stop_bits").as_deref() {
            None | Some("1") => 1,
            Some("2") => 2,
            Some(other) => return Err(format!("{}: is 1 or 2, not {other:?}", at("stop_bits"))),
        };
        let flow = match get("flow_control").as_deref() {
            None | Some("none") => Flow::None,
            Some("rts_cts" | "hardware") => Flow::Hardware,
            Some("xon_xoff" | "software") => Flow::Software,
            Some(other) => {
                return Err(format!(
                    "{}: is none, rts_cts or xon_xoff, not {other:?}",
                    at("flow_control")
                ));
            }
        };
        Ok(Self {
            path,
            baud,
            data_bits,
            parity,
            stop_bits,
            flow,
        })
    }

    /// As people write it: `/dev/ttyUSB0 9600 8N1`.
    pub(crate) fn shown(&self) -> String {
        let parity = match self.parity {
            Parity::None => 'N',
            Parity::Even => 'E',
            Parity::Odd => 'O',
        };
        let flow = match self.flow {
            Flow::None => "",
            Flow::Hardware => " rts_cts",
            Flow::Software => " xon_xoff",
        };
        format!(
            "{} {} {}{parity}{}{flow}",
            self.path, self.baud, self.data_bits, self.stop_bits
        )
    }

    /// How long one character takes on the line: its start bit, data bits, parity bit and stop bits.
    pub(crate) fn char_time(&self) -> Duration {
        let bits = 1
            + u64::from(self.data_bits)
            + u64::from(self.parity != Parity::None)
            + u64::from(self.stop_bits);
        Duration::from_micros(bits * 1_000_000 / u64::from(self.baud.max(1)))
    }
}

#[cfg(unix)]
pub(crate) use self::unix::Port;

#[cfg(unix)]
mod unix {
    use std::fs::File;
    use std::os::fd::OwnedFd;
    use std::sync::Arc;
    use std::time::Duration;

    use rustix::fs::{Mode, OFlags};
    use rustix::io::Errno;
    use rustix::termios::{self, ControlModes, InputModes, OptionalActions, QueueSelector, SpecialCodeIndex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::unix::pipe;

    use super::{Flow, Line, Parity};

    /// An open serial port, read and written without blocking. Tokio's pipe ends take any file descriptor that
    /// reads and writes as a stream, as a serial port does: one end reads it, another writes it, each through its
    /// own copy of the descriptor. A third is kept for the line's own calls (flushing, draining).
    #[derive(Debug)]
    pub(crate) struct Port {
        reader: tokio::sync::Mutex<pipe::Receiver>,
        writer: tokio::sync::Mutex<pipe::Sender>,
        control: Arc<OwnedFd>,
    }

    impl Port {
        /// Open and set up the port; only this process may open it while it is open. Within a Tokio runtime.
        pub(crate) fn open(line: &Line) -> Result<Self, String> {
            let path = &line.path;
            let fd = rustix::fs::open(
                path.as_str(),
                OFlags::RDWR | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|e| match e {
                Errno::NOENT => format!("there is no serial port {path}"),
                Errno::ACCESS | Errno::PERM => format!(
                    "cannot open {path}: permission denied (on Linux, the user OpenDuct runs as needs the group \
                     that owns the port, often dialout)"
                ),
                Errno::BUSY => format!("{path} is in use by another program"),
                other => format!("cannot open {path}: {other}"),
            })?;
            let mut t = termios::tcgetattr(&fd).map_err(|e| format!("{path} is not a serial port: {e}"))?;
            t.make_raw();
            let mut c = t.control_modes;
            c.remove(
                ControlModes::CSIZE | ControlModes::CSTOPB | ControlModes::PARENB | ControlModes::PARODD,
            );
            c.remove(ControlModes::CRTSCTS);
            c.insert(match line.data_bits {
                5 => ControlModes::CS5,
                6 => ControlModes::CS6,
                7 => ControlModes::CS7,
                _ => ControlModes::CS8,
            });
            if line.stop_bits == 2 {
                c.insert(ControlModes::CSTOPB);
            }
            match line.parity {
                Parity::None => {}
                Parity::Even => c.insert(ControlModes::PARENB),
                Parity::Odd => c.insert(ControlModes::PARENB | ControlModes::PARODD),
            }
            if line.flow == Flow::Hardware {
                c.insert(ControlModes::CRTSCTS);
            }
            // Not a modem: no carrier to wait for, and reading on.
            c.insert(ControlModes::CLOCAL | ControlModes::CREAD);
            t.control_modes = c;
            t.input_modes
                .remove(InputModes::IXON | InputModes::IXOFF | InputModes::IXANY);
            if line.flow == Flow::Software {
                t.input_modes.insert(InputModes::IXON | InputModes::IXOFF);
            }
            t.special_codes[SpecialCodeIndex::VMIN] = 0;
            t.special_codes[SpecialCodeIndex::VTIME] = 0;
            t.set_speed(line.baud)
                .map_err(|e| format!("{path} does not take {} baud: {e}", line.baud))?;
            termios::tcsetattr(&fd, OptionalActions::Now, &t)
                .map_err(|e| format!("cannot set up {path}: {e}"))?;
            // Another program opening it meanwhile would take bytes meant for this one.
            let _ = termios::ioctl_tiocexcl(&fd);
            let _ = termios::tcflush(&fd, QueueSelector::IOFlush);
            let copy = |fd: &OwnedFd| fd.try_clone().map_err(|e| format!("cannot use {path}: {e}"));
            let writer = pipe::Sender::from_file_unchecked(File::from(copy(&fd)?))
                .map_err(|e| format!("cannot wait on {path}: {e}"))?;
            let control = Arc::new(copy(&fd)?);
            let reader = pipe::Receiver::from_file_unchecked(File::from(fd))
                .map_err(|e| format!("cannot wait on {path}: {e}"))?;
            Ok(Self {
                reader: tokio::sync::Mutex::new(reader),
                writer: tokio::sync::Mutex::new(writer),
                control,
            })
        }

        /// What has arrived, waiting for at least one byte; 0 when the port has closed.
        pub(crate) async fn read(&self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.reader.lock().await.read(buf).await
        }

        pub(crate) async fn write_all(&self, bytes: &[u8]) -> std::io::Result<()> {
            self.writer.lock().await.write_all(bytes).await
        }

        /// Wait until what was written has left the port, or `wait` has passed.
        pub(crate) async fn drain(&self, wait: Duration) -> Result<(), String> {
            let control = Arc::clone(&self.control);
            let drained = tokio::task::spawn_blocking(move || termios::tcdrain(&*control));
            match tokio::time::timeout(wait, drained).await {
                Ok(Ok(Ok(()))) => Ok(()),
                Ok(Ok(Err(e))) => Err(format!("the serial port did not finish sending: {e}")),
                Ok(Err(e)) => Err(format!("the serial port did not finish sending: {e}")),
                Err(_) => Err(format!(
                    "the serial port did not finish sending within {wait:?} (is flow control holding it?)"
                )),
            }
        }

        /// Drop what arrived and was not read: before a request, so its answer is not mistaken for an old one.
        pub(crate) fn discard_input(&self) {
            let _ = termios::tcflush(&*self.control, QueueSelector::IFlush);
        }
    }
}

#[cfg(not(unix))]
#[derive(Debug)]
pub(crate) struct Port;

#[cfg(not(unix))]
impl Port {
    pub(crate) fn open(_line: &Line) -> Result<Self, String> {
        Err("serial ports are opened on Linux and macOS only".to_owned())
    }

    pub(crate) async fn read(&self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }

    pub(crate) async fn write_all(&self, _bytes: &[u8]) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub(crate) async fn drain(&self, _wait: Duration) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn discard_input(&self) {}
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn read(values: &[(&str, &str)]) -> Result<Line, String> {
        let values: Vec<(String, String)> = values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Line::read(&values, &|n| format!("from.serial.{n}"), None, Parity::None)
    }

    #[test]
    fn a_line_is_read_from_its_settings() {
        let l = read(&[("port", "/dev/ttyUSB0")]).unwrap();
        assert_eq!(l.shown(), "/dev/ttyUSB0 9600 8N1");
        let l = read(&[
            ("port", "/dev/ttyS1"),
            ("baud", "19200"),
            ("parity", "even"),
            ("stop_bits", "2"),
            ("data_bits", "7"),
            ("flow_control", "rts_cts"),
        ])
        .unwrap();
        assert_eq!(l.shown(), "/dev/ttyS1 19200 7E2 rts_cts");
        // 1 + 7 + 1 + 2 = 11 bits at 19200 a second.
        assert_eq!(l.char_time(), Duration::from_micros(572));
        assert_eq!(
            read(&[]).unwrap_err(),
            "from.serial.port: is required: the serial device, such as /dev/ttyUSB0"
        );
        assert!(
            read(&[("port", "/etc/passwd")])
                .unwrap_err()
                .contains("under /dev")
        );
        assert!(read(&[("port", "/dev/../etc/passwd")]).is_err());
        assert!(
            read(&[("port", "/dev/x"), ("baud", "fast")])
                .unwrap_err()
                .contains("such as 9600")
        );
        assert!(
            read(&[("port", "/dev/x"), ("parity", "mark")])
                .unwrap_err()
                .contains("none, even or odd")
        );
        assert!(read(&[("port", "/dev/x"), ("stop_bits", "1.5")]).is_err());
        let given = Line::read(
            &[],
            &|n| n.to_owned(),
            Some("/dev/ttyUSB1".to_owned()),
            Parity::Even,
        )
        .unwrap();
        assert_eq!(given.shown(), "/dev/ttyUSB1 9600 8E1");
    }
}
