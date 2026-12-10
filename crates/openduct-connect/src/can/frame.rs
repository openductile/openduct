// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! CAN frames as messages: a frame read becomes a JSON object (its id, data in hex, and flags), and a message of the
//! same shape is a frame to write. Ids and id filters as people write them. Nothing here needs a CAN interface, so
//! it is the same on every platform.

/// An 11-bit (standard) id's bits, and a 29-bit (extended) one's.
pub(crate) const SFF_MASK: u32 = 0x7ff;
pub(crate) const EFF_MASK: u32 = 0x1fff_ffff;
/// The flags the kernel keeps in a filter's id and mask: extended, and remote. (Only Linux has that kernel.)
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const EFF_FLAG: u32 = 0x8000_0000;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const RTR_FLAG: u32 = 0x4000_0000;
/// The lengths a CAN FD frame's data may have.
const FD_LENGTHS: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 32, 48, 64];

/// A frame's id: 11 bits, or 29 when extended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Id {
    pub(crate) id: u32,
    pub(crate) extended: bool,
}

impl Id {
    /// `0x123` or `291`. Written with more than three hex digits (`0x00000123`), or above 0x7FF, it is extended.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (id, digits) = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            Some(hex) if !hex.is_empty() && hex.len() <= 8 => (u32::from_str_radix(hex, 16).ok()?, hex.len()),
            Some(_) => return None,
            None => (text.parse::<u32>().ok()?, 0),
        };
        if id > EFF_MASK {
            return None;
        }
        Some(Self {
            id,
            extended: id > SFF_MASK || digits > 3,
        })
    }

    /// `0x123`, or `0x18fef100` for an extended id: as it is written back.
    pub(crate) fn shown(self) -> String {
        if self.extended {
            format!("0x{:08x}", self.id)
        } else {
            format!("0x{:03x}", self.id)
        }
    }
}

/// Which frames to read: an id, or the ids that match it in the bits of a mask (`0x100/0x700`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Filter {
    id: Id,
    mask: u32,
}

impl Filter {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (id, mask) = match text.split_once('/') {
            Some((id, mask)) => {
                let id = Id::parse(id)?;
                let mask = Id::parse(mask)?.id;
                (id, mask)
            }
            None => {
                let id = Id::parse(text)?;
                (id, if id.extended { EFF_MASK } else { SFF_MASK })
            }
        };
        Some(Self { id, mask })
    }

    /// Whether a data frame with this id passes.
    pub(crate) fn admits(&self, id: Id) -> bool {
        id.extended == self.id.extended && id.id & self.mask == self.id.id & self.mask
    }

    pub(crate) fn matches(&self, frame: &Frame) -> bool {
        !frame.remote && self.admits(frame.id)
    }

    /// As the kernel takes it, an id and a mask: data frames only, of the same kind (standard or extended).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn kernel(&self) -> (u32, u32) {
        let flag = if self.id.extended { EFF_FLAG } else { 0 };
        (self.id.id | flag, self.mask | EFF_FLAG | RTR_FLAG)
    }

    pub(crate) fn shown(&self) -> String {
        let full = if self.id.extended { EFF_MASK } else { SFF_MASK };
        if self.mask == full {
            self.id.shown()
        } else {
            format!("{}/0x{:x}", self.id.shown(), self.mask)
        }
    }
}

/// A frame: classic (up to 8 bytes) or CAN FD (up to 64).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Frame {
    pub(crate) id: Id,
    /// A remote frame asks for data and carries none.
    pub(crate) remote: bool,
    pub(crate) fd: bool,
    /// CAN FD's bit rate switch: the data went at the faster rate.
    pub(crate) brs: bool,
    pub(crate) data: Vec<u8>,
}

impl Frame {
    /// As a message's value: `{"id":"0x123","data":"0102"}`, its flags when set, and the signals decoded from it.
    pub(crate) fn json(&self, signals: &[(String, String)]) -> String {
        let mut out = format!(
            "{{\"id\":\"{}\",\"data\":\"{}\"",
            self.id.shown(),
            self.data.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        for (flag, name) in [
            (self.id.extended, "extended"),
            (self.fd, "fd"),
            (self.brs, "brs"),
            (self.remote, "remote"),
        ] {
            if flag {
                out.push_str(&format!(",\"{name}\":true"));
            }
        }
        if !signals.is_empty() {
            out.push_str(",\"signals\":{");
            for (i, (name, value)) in signals.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::Value::from(name.as_str()).to_string());
                out.push(':');
                out.push_str(value);
            }
            out.push('}');
        }
        out.push('}');
        out
    }

    /// A message's value as a frame to write: `{"id": "0x123", "data": "0102"}`, with `extended`, `fd` and `brs`
    /// when wanted. A frame read (its `signals` too) can be written as it is.
    pub(crate) fn from_json(value: &[u8]) -> Result<Self, String> {
        use serde_json::Value as J;
        let shape = "a frame is a JSON object: {\"id\": \"0x123\", \"data\": \"0102\"}, with extended, fd and brs \
                     when wanted";
        let fields: serde_json::Map<String, J> =
            serde_json::from_slice(value).map_err(|_| format!("the message is not a frame: {shape}"))?;
        if let Some(other) = fields
            .keys()
            .find(|k| !["id", "data", "extended", "fd", "brs", "remote", "signals"].contains(&k.as_str()))
        {
            return Err(format!("the message has {other:?}: {shape}"));
        }
        let flag = |name: &str| match fields.get(name) {
            None | Some(J::Null) => Ok(None),
            Some(J::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(format!("{name}: is true or false")),
        };
        let mut id = match fields.get("id") {
            Some(J::String(text)) => Id::parse(text),
            Some(J::Number(n)) => n
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .and_then(|n| Id::parse(&n.to_string())),
            _ => return Err(format!("id: is required: {shape}")),
        }
        .ok_or("id: is 0x000 to 0x7FF, or up to 0x1FFFFFFF for an extended id")?;
        match flag("extended")? {
            Some(true) => id.extended = true,
            Some(false) if id.id > SFF_MASK => {
                return Err(format!(
                    "id: {} does not fit 11 bits, and extended is false",
                    id.shown()
                ));
            }
            Some(false) => id.extended = false,
            None => {}
        }
        if flag("remote")? == Some(true) {
            return Err("remote frames are not written".to_owned());
        }
        let data = match fields.get("data") {
            None | Some(J::Null) => Vec::new(),
            Some(J::String(hex)) => {
                let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
                if !hex.len().is_multiple_of(2) {
                    return Err("data: is the frame's bytes in hex, two digits each".to_owned());
                }
                (0..hex.len())
                    .step_by(2)
                    .map(|i| hex.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()))
                    .collect::<Option<Vec<u8>>>()
                    .ok_or("data: is the frame's bytes in hex, two digits each")?
            }
            Some(_) => return Err("data: is the frame's bytes in hex, such as \"0102ff\"".to_owned()),
        };
        let brs = flag("brs")?.unwrap_or(false);
        let fd = flag("fd")?.unwrap_or(false) || brs || data.len() > 8;
        if fd && !FD_LENGTHS.contains(&data.len()) {
            return Err(format!(
                "data: a CAN FD frame is 0 to 8, 12, 16, 20, 24, 32, 48 or 64 bytes, not {}",
                data.len()
            ));
        }
        Ok(Self {
            id,
            remote: false,
            fd,
            brs,
            data,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn frame(id: &str, data: &[u8]) -> Frame {
        Frame {
            id: Id::parse(id).unwrap(),
            remote: false,
            fd: false,
            brs: false,
            data: data.to_vec(),
        }
    }

    #[test]
    fn ids_are_standard_unless_written_or_too_big_for_it() {
        assert_eq!(
            Id::parse("0x123"),
            Some(Id {
                id: 0x123,
                extended: false
            })
        );
        assert_eq!(
            Id::parse("291"),
            Some(Id {
                id: 0x123,
                extended: false
            })
        );
        assert_eq!(
            Id::parse("0x00000123"),
            Some(Id {
                id: 0x123,
                extended: true
            })
        );
        assert_eq!(
            Id::parse("0x18FEF100"),
            Some(Id {
                id: 0x18fe_f100,
                extended: true
            })
        );
        assert_eq!(Id::parse("2048").unwrap().shown(), "0x00000800");
        assert_eq!(Id::parse("0x7ff").unwrap().shown(), "0x7ff");
        for bad in ["0x20000000", "0x", "12a", "-1", "0x123456789"] {
            assert_eq!(Id::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn filters_match_ids_in_the_bits_of_their_mask() {
        let one = Filter::parse("0x123").unwrap();
        assert!(one.matches(&frame("0x123", &[])));
        assert!(!one.matches(&frame("0x124", &[])));
        assert!(!one.matches(&frame("0x00000123", &[])));
        assert_eq!(one.kernel(), (0x123, 0x7ff | EFF_FLAG | RTR_FLAG));
        let range = Filter::parse("0x100/0x700").unwrap();
        assert!(range.matches(&frame("0x1ff", &[])));
        assert!(!range.matches(&frame("0x200", &[])));
        assert_eq!(range.shown(), "0x100/0x700");
        let ext = Filter::parse("0x18fef100").unwrap();
        assert_eq!(
            ext.kernel(),
            (0x18fe_f100 | EFF_FLAG, EFF_MASK | EFF_FLAG | RTR_FLAG)
        );
        assert_eq!(ext.shown(), "0x18fef100");
        assert_eq!(Filter::parse("0x100/"), None);
    }

    #[test]
    fn frames_become_json_and_json_becomes_frames() {
        let mut f = frame("0x0cf00400", &[0x01, 0xa2]);
        f.fd = true;
        let signals = vec![("rpm".to_owned(), "1500.5".to_owned())];
        let json = f.json(&signals);
        assert_eq!(
            json,
            r#"{"id":"0x0cf00400","data":"01a2","extended":true,"fd":true,"signals":{"rpm":1500.5}}"#
        );
        assert_eq!(Frame::from_json(json.as_bytes()).unwrap(), f);
        assert_eq!(
            Frame::from_json(br#"{"id": 291, "data": "01 02"}"#).unwrap(),
            frame("0x123", &[1, 2])
        );
        let long =
            Frame::from_json(format!(r#"{{"id":"0x123","data":"{}"}}"#, "ab".repeat(12)).as_bytes()).unwrap();
        assert!(long.fd);
        for (bad, why) in [
            (r#"{"data":"01"}"#, "id: is required"),
            (r#"{"id":"0x800","extended":false}"#, "does not fit 11 bits"),
            (r#"{"id":"0x1","data":"012"}"#, "two digits each"),
            (r#"{"id":"0x1","data":"0102030405060708090a"}"#, "not 10"),
            (r#"{"id":"0x1","remote":true}"#, "remote frames are not written"),
            (r#"{"id":"0x1","dlc":2}"#, "the message has \"dlc\""),
            (r#"{"id":"0x1","fd":"yes"}"#, "fd: is true or false"),
            ("0102", "the message is not a frame"),
        ] {
            let err = Frame::from_json(bad.as_bytes()).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
    }
}
