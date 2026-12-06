// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The client a desktop is seen and worked through: RFB, the protocol of VNC (RFC 6143), written here on what
//! OpenDuct already has. Versions 3.3, 3.7 and 3.8; no sign-in or VNC's password check ([`super::des`]); the picture
//! asked for whole, in raw pixels, and kept as RGB; the pointer moved and pressed, keys pressed. Every size the
//! server names is bounded before anything is kept, and every wait ends at the session's time.
//!
//! What goes over the connection is not encrypted (VNC's own password check proves the password and protects
//! nothing after it): the desktop belongs on a network the installation trusts, or behind a tunnel.

use std::time::Instant;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// The largest desktop taken, in pixels.
pub(crate) const MAX_WIDTH: u16 = 4096;
pub(crate) const MAX_HEIGHT: u16 = 2304;
/// The most rectangles one update holds, and the most text a server's clipboard note may hold.
const MAX_RECTANGLES: u16 = 20_000;
const MAX_CUT_TEXT: u32 = 4 * 1024 * 1024;

/// The pointer's buttons, as RFB counts them.
pub(crate) const LEFT: u8 = 1;
pub(crate) const MIDDLE: u8 = 2;
pub(crate) const RIGHT: u8 = 4;
pub(crate) const WHEEL_UP: u8 = 8;
pub(crate) const WHEEL_DOWN: u8 = 16;
pub(crate) const WHEEL_LEFT: u8 = 32;
pub(crate) const WHEEL_RIGHT: u8 = 64;

/// A desktop, connected.
pub(crate) struct Desktop {
    stream: TcpStream,
    at: String,
    pub width: u16,
    pub height: u16,
    /// What the desktop calls itself.
    pub name: String,
    /// The picture: three bytes a pixel (red, green, blue), row by row.
    frame: Vec<u8>,
    /// When the session's time is over.
    pub until: Instant,
    /// Where the pointer is, and which buttons are down.
    pub pointer: (u16, u16),
    buttons: u8,
}

impl std::fmt::Debug for Desktop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Desktop")
            .field("at", &self.at)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// What a kind of sign-in is called, for a refusal a person can act on.
fn security_name(kind: u8) -> String {
    match kind {
        1 => "none".to_owned(),
        2 => "a VNC password".to_owned(),
        5 | 129 => "RealVNC's own".to_owned(),
        16 => "TightVNC's own".to_owned(),
        18 => "TLS".to_owned(),
        19 => "VeNCrypt".to_owned(),
        30..=35 => "Apple's own".to_owned(),
        other => format!("type {other}"),
    }
}

impl Desktop {
    async fn fill(&mut self, buffer: &mut [u8]) -> Result<(), String> {
        match tokio::time::timeout_at(self.until.into(), self.stream.read_exact(buffer)).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) => Err(format!("{} closed the connection ({e})", self.at)),
            Err(_) => Err("the desktop session's time ran out".to_owned()),
        }
    }

    async fn bytes<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut out = [0u8; N];
        self.fill(&mut out).await?;
        Ok(out)
    }

    async fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.bytes().await?))
    }

    async fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_be_bytes(self.bytes().await?))
    }

    async fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.stream
            .write_all(bytes)
            .await
            .map_err(|e| format!("{} could not be written to: {e}", self.at))
    }

    /// Why the server refused, as it says it (bounded).
    async fn reason(&mut self) -> String {
        let Ok(length) = self.u32().await else {
            return String::new();
        };
        let mut said = vec![0u8; usize::try_from(length.min(512)).unwrap_or(0)];
        if self.fill(&mut said).await.is_err() {
            return String::new();
        }
        String::from_utf8_lossy(&said).into_owned()
    }

    /// Makes the RFB handshake over `stream` - the desktop called `at` in messages - signing in with `password`
    /// when the server asks for one, and fetches the first picture.
    pub(crate) async fn start(
        stream: TcpStream,
        at: &str,
        password: Option<&str>,
        until: Instant,
    ) -> Result<Self, String> {
        let mut d = Self {
            stream,
            at: at.to_owned(),
            width: 0,
            height: 0,
            name: String::new(),
            frame: Vec::new(),
            until,
            pointer: (0, 0),
            buttons: 0,
        };
        let hello: [u8; 12] = d.bytes().await?;
        let said = String::from_utf8_lossy(&hello).into_owned();
        let version = said
            .strip_prefix("RFB ")
            .and_then(|v| v.trim_end().split_once('.'))
            .and_then(|(major, minor)| Some((major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?)))
            .ok_or_else(|| format!("{at} is not a VNC server (it said {said:?})"))?;
        let minor = match version {
            (3, 0..=6) => 3,
            (3, 7) => 7,
            (3, _) | (4.., _) => 8,
            _ => {
                return Err(format!(
                    "{at} speaks a VNC version OpenDuct does not ({})",
                    said.trim()
                ));
            }
        };
        d.send(format!("RFB 003.00{minor}\n").as_bytes()).await?;
        // Which sign-in: the server's choice (3.3), or this side's among what it offers.
        let kind = if minor == 3 {
            match d.u32().await? {
                0 => return Err(format!("{at} refused the connection: {}", d.reason().await)),
                kind => u8::try_from(kind).unwrap_or(0),
            }
        } else {
            let count = d.bytes::<1>().await?[0];
            if count == 0 {
                return Err(format!("{at} refused the connection: {}", d.reason().await));
            }
            let mut offered = vec![0u8; usize::from(count)];
            d.fill(&mut offered).await?;
            let kind = if offered.contains(&1) {
                1
            } else if offered.contains(&2) {
                2
            } else {
                let names: Vec<String> = offered.iter().map(|k| security_name(*k)).collect();
                return Err(format!(
                    "{at} offers no sign-in OpenDuct has (it offers {}): set the server to a VNC password",
                    names.join(", ")
                ));
            };
            d.send(&[kind]).await?;
            kind
        };
        match kind {
            1 => {}
            2 => {
                let password = password.filter(|p| !p.is_empty()).ok_or_else(|| {
                    format!("{at} asks for a VNC password: give the step a vnc credential that holds it")
                })?;
                let challenge: [u8; 16] = d.bytes().await?;
                d.send(&super::des::vnc_response(password, challenge)).await?;
            }
            other => {
                return Err(format!(
                    "{at} asks for a sign-in OpenDuct does not have ({})",
                    security_name(other)
                ));
            }
        }
        // 3.8 says how the sign-in went always; before it, only after a password.
        if (minor == 8 || kind == 2) && d.u32().await? != 0 {
            let why = if minor == 8 {
                d.reason().await
            } else {
                String::new()
            };
            return Err(format!(
                "{at} refused the sign-in{}",
                if why.is_empty() {
                    ": is the password right?".to_owned()
                } else {
                    format!(": {why}")
                }
            ));
        }
        // Shared: whoever else looks at the desktop stays connected.
        d.send(&[1]).await?;
        d.width = d.u16().await?;
        d.height = d.u16().await?;
        let _format: [u8; 16] = d.bytes().await?;
        let name_length = d.u32().await?;
        if name_length > 4096 {
            return Err(format!("{at} names itself with more than a name should hold"));
        }
        let mut name = vec![0u8; usize::try_from(name_length).unwrap_or(0)];
        d.fill(&mut name).await?;
        d.name = String::from_utf8_lossy(&name).chars().take(200).collect();
        d.sized()?;
        // Pixels as four bytes - blue, green, red, one unused - whatever the server would rather send.
        let mut format = vec![0u8, 0, 0, 0, 32, 24, 0, 1];
        for most in [255u16, 255, 255] {
            format.extend_from_slice(&most.to_be_bytes());
        }
        format.extend_from_slice(&[16, 8, 0, 0, 0, 0]);
        d.send(&format).await?;
        // Raw pixels only, and word when the desktop's size changes.
        let mut encodings = vec![2u8, 0, 0, 2];
        encodings.extend_from_slice(&0i32.to_be_bytes());
        encodings.extend_from_slice(&(-223i32).to_be_bytes());
        d.send(&encodings).await?;
        d.refresh().await?;
        Ok(d)
    }

    /// Checks the size the server names, and makes room for its picture.
    fn sized(&mut self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 || self.width > MAX_WIDTH || self.height > MAX_HEIGHT {
            return Err(format!(
                "{}'s desktop is {} by {}: at most {MAX_WIDTH} by {MAX_HEIGHT} is taken",
                self.at, self.width, self.height
            ));
        }
        self.frame = vec![0; usize::from(self.width) * usize::from(self.height) * 3];
        Ok(())
    }

    /// Asks for the whole picture and takes it.
    pub(crate) async fn refresh(&mut self) -> Result<(), String> {
        let mut request = vec![3u8, 0, 0, 0, 0, 0];
        request.extend_from_slice(&self.width.to_be_bytes());
        request.extend_from_slice(&self.height.to_be_bytes());
        self.send(&request).await?;
        loop {
            match self.bytes::<1>().await?[0] {
                0 => {
                    let _pad: [u8; 1] = self.bytes().await?;
                    let rectangles = self.u16().await?;
                    if rectangles > MAX_RECTANGLES {
                        return Err(format!("{} sent an update of too many parts", self.at));
                    }
                    let mut resized = false;
                    for _ in 0..rectangles {
                        resized |= self.rectangle().await?;
                    }
                    if resized {
                        // A desktop of another size: its picture is asked for anew.
                        return Box::pin(self.refresh()).await;
                    }
                    return Ok(());
                }
                // A colour map (not used with true colour): passed over.
                1 => {
                    let _pad: [u8; 1] = self.bytes().await?;
                    let _first = self.u16().await?;
                    let colours = self.u16().await?;
                    let mut skipped = vec![0u8; usize::from(colours) * 6];
                    self.fill(&mut skipped).await?;
                }
                // A bell.
                2 => {}
                // What the desktop's clipboard holds: passed over.
                3 => {
                    let _pad: [u8; 3] = self.bytes().await?;
                    let length = self.u32().await?;
                    if length > MAX_CUT_TEXT {
                        return Err(format!("{} sent more clipboard than is taken", self.at));
                    }
                    let mut skipped = vec![0u8; usize::try_from(length).unwrap_or(0)];
                    self.fill(&mut skipped).await?;
                }
                other => {
                    return Err(format!(
                        "{} sent a message OpenDuct does not read (type {other})",
                        self.at
                    ));
                }
            }
        }
    }

    /// One part of an update; true when it says the desktop's size changed.
    async fn rectangle(&mut self) -> Result<bool, String> {
        let (x, y, w, h) = (
            self.u16().await?,
            self.u16().await?,
            self.u16().await?,
            self.u16().await?,
        );
        let encoding = i32::from_be_bytes(self.bytes().await?);
        match encoding {
            0 => {
                let inside = u32::from(x) + u32::from(w) <= u32::from(self.width)
                    && u32::from(y) + u32::from(h) <= u32::from(self.height);
                if !inside {
                    return Err(format!("{} sent pixels outside its own desktop", self.at));
                }
                let mut row = vec![0u8; usize::from(w) * 4];
                for line in 0..usize::from(h) {
                    self.fill(&mut row).await?;
                    let start = ((usize::from(y) + line) * usize::from(self.width) + usize::from(x)) * 3;
                    let Some(into) = self.frame.get_mut(start..start + usize::from(w) * 3) else {
                        return Err(format!("{} sent pixels outside its own desktop", self.at));
                    };
                    for ([b, g, r, _], [to_r, to_g, to_b]) in
                        row.as_chunks::<4>().0.iter().zip(into.as_chunks_mut::<3>().0)
                    {
                        (*to_r, *to_g, *to_b) = (*r, *g, *b);
                    }
                }
                Ok(false)
            }
            -223 => {
                self.width = w;
                self.height = h;
                self.sized()?;
                Ok(true)
            }
            other => Err(format!(
                "{} sent pixels packed in a way OpenDuct did not ask for ({other})",
                self.at
            )),
        }
    }

    /// The picture: its RGB bytes, its width and its height.
    pub(crate) fn frame(&self) -> (&[u8], u16, u16) {
        (&self.frame, self.width, self.height)
    }

    async fn pointer_event(&mut self) -> Result<(), String> {
        let mut event = vec![5u8, self.buttons];
        event.extend_from_slice(&self.pointer.0.to_be_bytes());
        event.extend_from_slice(&self.pointer.1.to_be_bytes());
        self.send(&event).await
    }

    /// Moves the pointer (inside the desktop, whatever was asked).
    pub(crate) async fn move_to(&mut self, x: u16, y: u16) -> Result<(), String> {
        self.pointer = (
            x.min(self.width.saturating_sub(1)),
            y.min(self.height.saturating_sub(1)),
        );
        self.pointer_event().await
    }

    /// Presses (or lets go of) buttons where the pointer is.
    pub(crate) async fn button(&mut self, button: u8, down: bool) -> Result<(), String> {
        if down {
            self.buttons |= button;
        } else {
            self.buttons &= !button;
        }
        self.pointer_event().await
    }

    /// Presses (or lets go of) a key, by its X11 keysym.
    pub(crate) async fn key(&mut self, keysym: u32, down: bool) -> Result<(), String> {
        let mut event = vec![4u8, u8::from(down), 0, 0];
        event.extend_from_slice(&keysym.to_be_bytes());
        self.send(&event).await
    }

    /// Lets go of every button, and closes the connection.
    pub(crate) async fn close(mut self) {
        self.buttons = 0;
        let _ = self.pointer_event().await;
        let _ = self.stream.shutdown().await;
    }
}

/// The keysym of a character: Latin-1 as it is, anything else by its Unicode number.
pub(crate) fn keysym_of(c: char) -> u32 {
    match c {
        '\n' | '\r' => 0xff0d,
        '\t' => 0xff09,
        c if (c as u32) < 0x100 => c as u32,
        c => 0x0100_0000 + c as u32,
    }
}

/// The keysym of a key by its name, as the models name keys (`Return`, `ctrl`, `Page_Down`, `F5`, `a`).
pub(crate) fn keysym_named(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    Some(match lower.as_str() {
        "return" | "enter" | "kp_enter" => 0xff0d,
        "tab" => 0xff09,
        "escape" | "esc" => 0xff1b,
        "backspace" => 0xff08,
        "delete" | "del" => 0xffff,
        "insert" => 0xff63,
        "space" => 0x20,
        "up" | "arrowup" => 0xff52,
        "down" | "arrowdown" => 0xff54,
        "left" | "arrowleft" => 0xff51,
        "right" | "arrowright" => 0xff53,
        "home" => 0xff50,
        "end" => 0xff57,
        "page_up" | "pageup" | "prior" => 0xff55,
        "page_down" | "pagedown" | "next" => 0xff56,
        "shift" | "shift_l" => 0xffe1,
        "ctrl" | "control" | "control_l" => 0xffe3,
        "alt" | "alt_l" | "option" => 0xffe9,
        "super" | "super_l" | "cmd" | "command" | "win" | "meta" => 0xffeb,
        "caps_lock" | "capslock" => 0xffe5,
        "print" | "printscreen" => 0xff61,
        "menu" => 0xff67,
        _ => {
            if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u32>().ok())
                && (1..=24).contains(&n)
            {
                return Some(0xffbd + n);
            }
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(only), None) => keysym_of(only),
                _ => return None,
            }
        }
    })
}
