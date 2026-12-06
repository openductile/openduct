// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A stand-in for a desktop's VNC server, for the computer tests: an RFB 3.8 server on this machine with a picture
//! of its own - a grey screen with one blue button, which turns green when the left button is pressed on it - that
//! signs clients in with none or with VNC's password check, sends its picture raw when asked, and keeps every
//! pointer and key event it is sent.
//!
//! Its password check compares the client's answer with one recorded from OpenDuct's own client for the password
//! `stand-in` and this server's fixed challenge: it shows the exchange holds together, not that a real VNC server
//! would accept the answer.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// The answer to this server's challenge for the password `stand-in`.
const EXPECTED: [u8; 16] = [
    237, 4, 231, 84, 42, 184, 181, 1, 61, 246, 167, 251, 8, 234, 154, 52,
];
/// Where the button is: left, top, right, bottom.
pub(crate) const BUTTON: (u16, u16, u16, u16) = (100, 50, 200, 90);

#[derive(Debug, Default)]
pub(crate) struct Screen {
    pub width: u16,
    pub height: u16,
    /// Whether clients sign in with the password.
    pub password: bool,
    /// How often the button was pressed.
    pub pressed: usize,
    /// Every pointer event: the buttons down, and where.
    pub pointer: Vec<(u8, u16, u16)>,
    /// Every key event: down or up, and the keysym.
    pub keys: Vec<(bool, u32)>,
    /// How often the picture was asked for.
    pub asked: usize,
    buttons: u8,
}

fn exact<const N: usize>(stream: &mut TcpStream) -> Option<[u8; N]> {
    let mut out = [0u8; N];
    stream.read_exact(&mut out).ok()?;
    Some(out)
}

fn picture(screen: &Screen) -> Vec<u8> {
    let mut out = vec![0u8, 0, 0, 1, 0, 0, 0, 0];
    out.extend_from_slice(&screen.width.to_be_bytes());
    out.extend_from_slice(&screen.height.to_be_bytes());
    out.extend_from_slice(&0i32.to_be_bytes());
    for y in 0..screen.height {
        for x in 0..screen.width {
            let on_button = x >= BUTTON.0 && x < BUTTON.2 && y >= BUTTON.1 && y < BUTTON.3;
            let (r, g, b) = match (on_button, screen.pressed > 0) {
                (true, true) => (0, 200, 0),
                (true, false) => (0, 0, 200),
                (false, _) => (40, 40, 40),
            };
            out.extend_from_slice(&[b, g, r, 0]);
        }
    }
    out
}

fn serve(mut stream: TcpStream, screen: &Arc<Mutex<Screen>>) -> Option<()> {
    stream.write_all(b"RFB 003.008\n").ok()?;
    let _version: [u8; 12] = exact(&mut stream)?;
    let password = screen.lock().unwrap().password;
    stream.write_all(&[1, if password { 2 } else { 1 }]).ok()?;
    let _chosen: [u8; 1] = exact(&mut stream)?;
    if password {
        let challenge: Vec<u8> = (0..16u8).map(|i| i * 7 + 3).collect();
        stream.write_all(&challenge).ok()?;
        let answer: [u8; 16] = exact(&mut stream)?;
        if answer != EXPECTED {
            let why = b"the password is wrong";
            stream.write_all(&1u32.to_be_bytes()).ok()?;
            stream.write_all(&(why.len() as u32).to_be_bytes()).ok()?;
            stream.write_all(why).ok()?;
            return None;
        }
    }
    stream.write_all(&0u32.to_be_bytes()).ok()?;
    let _shared: [u8; 1] = exact(&mut stream)?;
    let (width, height) = {
        let s = screen.lock().unwrap();
        (s.width, s.height)
    };
    let name = b"Stand-in desktop";
    let mut init = Vec::new();
    init.extend_from_slice(&width.to_be_bytes());
    init.extend_from_slice(&height.to_be_bytes());
    init.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
    init.extend_from_slice(&(name.len() as u32).to_be_bytes());
    init.extend_from_slice(name);
    stream.write_all(&init).ok()?;
    loop {
        match exact::<1>(&mut stream)?[0] {
            0 => drop(exact::<19>(&mut stream)?),
            2 => {
                let head: [u8; 3] = exact(&mut stream)?;
                let count = u16::from_be_bytes([head[1], head[2]]);
                let mut encodings = vec![0u8; usize::from(count) * 4];
                stream.read_exact(&mut encodings).ok()?;
            }
            3 => {
                let _request: [u8; 9] = exact(&mut stream)?;
                let update = {
                    let mut s = screen.lock().unwrap();
                    s.asked += 1;
                    picture(&s)
                };
                stream.write_all(&update).ok()?;
            }
            4 => {
                let event: [u8; 7] = exact(&mut stream)?;
                let keysym = u32::from_be_bytes([event[3], event[4], event[5], event[6]]);
                screen.lock().unwrap().keys.push((event[0] == 1, keysym));
            }
            5 => {
                let event: [u8; 5] = exact(&mut stream)?;
                let (x, y) = (
                    u16::from_be_bytes([event[1], event[2]]),
                    u16::from_be_bytes([event[3], event[4]]),
                );
                let mut s = screen.lock().unwrap();
                let pressed_now = event[0] & 1 == 1 && s.buttons & 1 == 0;
                if pressed_now && x >= BUTTON.0 && x < BUTTON.2 && y >= BUTTON.1 && y < BUTTON.3 {
                    s.pressed += 1;
                }
                s.buttons = event[0];
                s.pointer.push((event[0], x, y));
            }
            6 => {
                let head: [u8; 7] = exact(&mut stream)?;
                let mut text = vec![0u8; u32::from_be_bytes([head[3], head[4], head[5], head[6]]) as usize];
                stream.read_exact(&mut text).ok()?;
            }
            _ => return None,
        }
    }
}

/// Starts the stand-in; answers its port and its screen.
pub(crate) fn desktop(width: u16, height: u16, password: bool) -> (u16, Arc<Mutex<Screen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let screen = Arc::new(Mutex::new(Screen {
        width,
        height,
        password,
        ..Screen::default()
    }));
    let shared = Arc::clone(&screen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let screen = Arc::clone(&shared);
            std::thread::spawn(move || serve(stream, &screen));
        }
    });
    (port, screen)
}
