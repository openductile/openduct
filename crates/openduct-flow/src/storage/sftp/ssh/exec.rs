// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A command run on the server (RFC 4254, section 6.5): a session channel, an `exec` request, what the command reads
//! written to it, and its two outputs read to their end with its exit status. Each output is kept up to a size; past
//! it the rest is read and let go, so the command is never held up by a window this side stopped opening.

use std::time::Duration;

use super::{
    CHANNEL_CLOSE, CHANNEL_DATA, CHANNEL_EOF, CHANNEL_EXTENDED_DATA, CHANNEL_FAILURE, CHANNEL_OPEN,
    CHANNEL_OPEN_CONFIRMATION, CHANNEL_OPEN_FAILURE, CHANNEL_REQUEST, CHANNEL_SUCCESS, CHANNEL_WINDOW_ADJUST,
    In, OUR_MAX_PACKET, Out, Transport, WINDOW,
};

/// What a command gave: its outputs as far as they were kept, and how it ended.
#[derive(Debug, Default)]
pub(crate) struct Ran {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_cut: bool,
    pub stderr_cut: bool,
    pub exit: Option<u32>,
    pub signal: Option<String>,
}

/// The channel a command runs on, as this side keeps it.
struct Session {
    remote: u32,
    remote_window: u64,
    remote_max: usize,
    local_window: u32,
    most: usize,
    closed: bool,
    ran: Ran,
}

fn keep(into: &mut Vec<u8>, cut: &mut bool, data: &[u8], most: usize) {
    let n = most.saturating_sub(into.len()).min(data.len());
    into.extend_from_slice(data.get(..n).unwrap_or_default());
    if n < data.len() {
        *cut = true;
    }
}

impl Transport {
    /// One message of the command's channel.
    async fn exec_message(&mut self, s: &mut Session, m: &[u8]) -> Result<(), String> {
        let mut r = In::new(m.get(1..).unwrap_or_default());
        let kind = m.first().copied();
        let _channel = r.u32()?;
        match kind {
            Some(CHANNEL_DATA | CHANNEL_EXTENDED_DATA) => {
                let errors = kind == Some(CHANNEL_EXTENDED_DATA);
                if errors {
                    let _stream = r.u32()?;
                }
                let data = r.string()?;
                let n = u32::try_from(data.len()).unwrap_or(u32::MAX);
                s.local_window = s
                    .local_window
                    .checked_sub(n)
                    .ok_or_else(|| format!("{} sent more than it was let", self.host))?;
                if errors {
                    keep(&mut s.ran.stderr, &mut s.ran.stderr_cut, data, s.most);
                } else {
                    keep(&mut s.ran.stdout, &mut s.ran.stdout_cut, data, s.most);
                }
                if s.local_window < WINDOW / 2 {
                    let add = WINDOW - s.local_window;
                    s.local_window = WINDOW;
                    self.send(&Out::new(CHANNEL_WINDOW_ADJUST).u32(s.remote).u32(add).0)
                        .await?;
                }
            }
            Some(CHANNEL_WINDOW_ADJUST) => {
                s.remote_window = s
                    .remote_window
                    .saturating_add(u64::from(r.u32()?))
                    .min(u64::from(u32::MAX));
            }
            Some(CHANNEL_CLOSE) => s.closed = true,
            Some(CHANNEL_REQUEST) => {
                let name = r.text()?;
                let wants_answer = r.bool()?;
                match name.as_str() {
                    "exit-status" => s.ran.exit = Some(r.u32()?),
                    "exit-signal" => {
                        s.ran.signal = Some(r.text()?.chars().take(32).collect());
                    }
                    _ => {}
                }
                if wants_answer {
                    self.send(&Out::new(CHANNEL_FAILURE).u32(s.remote).0).await?;
                }
            }
            // The end of its outputs (the close follows), and anything else, need no answer.
            _ => {}
        }
        Ok(())
    }

    /// Runs `line` on the server, as its shell reads it, giving the command `input` to read; each output is kept up
    /// to `most` bytes. A wait for the server longer than `quiet` ends it (a command may be silent that long).
    pub(crate) async fn exec(
        &mut self,
        line: &str,
        input: &[u8],
        most: usize,
        quiet: Duration,
    ) -> Result<Ran, String> {
        self.read_time = quiet;
        let open = Out::new(CHANNEL_OPEN)
            .text("session")
            .u32(0)
            .u32(WINDOW)
            .u32(OUR_MAX_PACKET)
            .0;
        self.send(&open).await?;
        let m = self.next().await?;
        let mut r = In::new(m.get(1..).unwrap_or_default());
        let mut s = match m.first().copied() {
            Some(CHANNEL_OPEN_CONFIRMATION) => {
                let _ours = r.u32()?;
                let remote = r.u32()?;
                let window = r.u32()?;
                let max = r.u32()?;
                Session {
                    remote,
                    remote_window: u64::from(window),
                    remote_max: usize::try_from(max).unwrap_or(32_768).clamp(1024, 32_768),
                    local_window: WINDOW,
                    most,
                    closed: false,
                    ran: Ran::default(),
                }
            }
            Some(CHANNEL_OPEN_FAILURE) => return Err(format!("{} would not open a channel", self.host)),
            _ => return Err(format!("{} answered in a way SSH does not", self.host)),
        };
        let request = Out::new(CHANNEL_REQUEST)
            .u32(s.remote)
            .text("exec")
            .bool(true)
            .text(line)
            .0;
        self.send(&request).await?;
        loop {
            let m = self.next().await?;
            match m.first().copied() {
                Some(CHANNEL_SUCCESS) => break,
                Some(CHANNEL_FAILURE) => return Err(format!("{} does not run commands", self.host)),
                _ => self.exec_message(&mut s, &m).await?,
            }
        }
        // What the command reads, as much at a time as the server lets; then the end of it.
        let mut left = input;
        while !left.is_empty() && !s.closed {
            if s.remote_window == 0 {
                let m = self.next().await?;
                self.exec_message(&mut s, &m).await?;
                continue;
            }
            let n = left
                .len()
                .min(s.remote_max)
                .min(usize::try_from(s.remote_window).unwrap_or(s.remote_max));
            let (now, rest) = left.split_at(n);
            self.send(&Out::new(CHANNEL_DATA).u32(s.remote).string(now).0)
                .await?;
            s.remote_window -= u64::try_from(n).unwrap_or(0);
            left = rest;
        }
        if !s.closed {
            self.send(&Out::new(CHANNEL_EOF).u32(s.remote).0).await?;
        }
        while !s.closed {
            let m = self.next().await?;
            self.exec_message(&mut s, &m).await?;
        }
        let _ = self.send(&Out::new(CHANNEL_CLOSE).u32(s.remote).0).await;
        Ok(s.ran)
    }
}
