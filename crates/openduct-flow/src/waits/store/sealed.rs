// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Keep nothing: what a run that waits holds of its values - its record, and the answer given to it - is written
//! sealed, with a key the program is given ([`Seal`]: the studio's, the same that seals credentials), so the disk holds
//! no value of it even while it waits. A record is sealed bound to its own key (`wait/<token>`), so it opens as
//! nothing else. A record written sealed is read in either mode; one written while the installation keeps values is
//! written as it is.

use std::sync::Arc;

use serde_json::{Value as Json, json};

/// Seals and opens bytes, bound to a name: what the program keeps its secrets with.
pub trait Seal: Send + Sync + std::fmt::Debug {
    /// `plain`, sealed and bound to `bound`, as text.
    fn seal(&self, bound: &str, plain: &[u8]) -> Result<String, String>;
    /// What `sealed` held, when it was sealed with this key and bound to `bound`.
    fn open(&self, bound: &str, sealed: &str) -> Option<Vec<u8>>;
}

/// Whether records of this key hold a run's values: its record, an answer, both written again.
fn holds_values(key: &str) -> bool {
    ["wait/", "claim/", "again/"].iter().any(|p| key.starts_with(p))
}

/// `value`, as a record of `key` is written: sealed when the installation keeps no values and holds some, else as
/// it is.
pub(super) fn sealed(seal: Option<&Arc<dyn Seal>>, key: &str, value: &Json) -> Result<Json, String> {
    match seal {
        Some(seal) if !crate::keep_values::keeps() && holds_values(key) => {
            let text = seal.seal(key, value.to_string().as_bytes())?;
            Ok(json!({ "sealed": text }))
        }
        _ => Ok(value.clone()),
    }
}

/// `value`, a record of `key` as read: opened when it was written sealed (nothing when it cannot be), else as it is.
pub(super) fn opened(seal: Option<&Arc<dyn Seal>>, key: &str, value: Json) -> Json {
    let Some(text) = value.get("sealed").and_then(Json::as_str) else {
        return value;
    };
    seal.and_then(|s| s.open(key, text))
        .and_then(|plain| serde_json::from_slice(&plain).ok())
        .unwrap_or(Json::Null)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// A stand-in that turns bytes around and keeps the name bound.
    #[derive(Debug)]
    struct Backwards;

    impl Seal for Backwards {
        fn seal(&self, bound: &str, plain: &[u8]) -> Result<String, String> {
            let mut b = plain.to_vec();
            b.reverse();
            Ok(format!("{bound}|{}", hex(&b)))
        }
        fn open(&self, bound: &str, sealed: &str) -> Option<Vec<u8>> {
            let (b, h) = sealed.split_once('|')?;
            if b != bound {
                return None;
            }
            let mut out: Vec<u8> = (0..h.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok())
                .collect::<Option<_>>()?;
            out.reverse();
            Some(out)
        }
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn a_waiting_runs_values_are_sealed_bound_to_its_record_and_opened_again() {
        crate::keep_values::on_this_thread(crate::keep_values::KeepValues::None);
        let seal: Arc<dyn Seal> = Arc::new(Backwards);
        let value = json!({ "run": "1-1", "value": "canary-sealed-01" });
        let kept = sealed(Some(&seal), "wait/abc", &value).unwrap();
        assert!(!kept.to_string().contains("canary-sealed-01"), "{kept}");
        assert_eq!(opened(Some(&seal), "wait/abc", kept.clone()), value);
        assert_eq!(
            opened(Some(&seal), "wait/other", kept.clone()),
            Json::Null,
            "bound to its record"
        );
        assert_eq!(
            opened(None, "wait/abc", kept),
            Json::Null,
            "without the key, nothing"
        );
        // What holds no values, and no key given, is written as it is.
        assert_eq!(sealed(Some(&seal), "done/abc", &value).unwrap(), value);
        assert_eq!(sealed(None, "wait/abc", &value).unwrap(), value);
        crate::keep_values::on_this_thread(crate::keep_values::KeepValues::All);
        assert_eq!(
            sealed(Some(&seal), "wait/abc", &value).unwrap(),
            value,
            "kept as it is when keeping"
        );
    }
}
