// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Keep nothing: what a run that waits holds of its values - its record, and the answer given to it - is written
//! sealed, with a key the program is given ([`Seal`]: the studio's, the same that seals credentials), so the disk holds
//! no value of it even while it waits. A record is sealed bound to its own key (`wait/<token>`), so it opens as
//! nothing else. A record written sealed is read in either mode; one written while the installation keeps values is
//! written as it is.
//!
//! A record that holds a file link's token ([`crate::files::share`]) is sealed whole in either mode: the token is
//! never written as it is.
//!
//! In either mode, the values a waiting agent's masked conversation stands for ([`crate::agent::park::Held`]), and
//! the page that shows a person the call's arguments as they will run, are sealed on their own within its record,
//! whenever there is a key to seal them with: the record holds no more than the model was shown, and the values come
//! back only to the run that goes on and to the page.

use std::sync::Arc;

use serde_json::{Value as Json, json};

/// Seals and opens bytes, bound to a name: what the program keeps its secrets with.
pub trait Seal: Send + Sync + std::fmt::Debug {
    /// `plain`, sealed and bound to `bound`, as text.
    fn seal(&self, bound: &str, plain: &[u8]) -> Result<String, String>;
    /// What `sealed` held, when it was sealed with this key and bound to `bound`.
    fn open(&self, bound: &str, sealed: &str) -> Option<Vec<u8>>;
}

/// Whether records of this key hold a run's values: its record, an answer, both written again - and where its
/// reminders went (an address may be the record's).
fn holds_values(key: &str) -> bool {
    ["wait/", "claim/", "again/", "reminded/"]
        .iter()
        .any(|p| key.starts_with(p))
}

/// Where a waiting run is in a record: a `wait/` record is one, and an `again/` record holds one.
const WAITING_AT: [&str; 2] = ["/waiting", "/wait/waiting"];

/// What of a waiting agent's record is sealed in either mode: its masked values, and its approval's page.
const AGENTS_OWN: [&str; 2] = [crate::agent::park::MASKED_VALUES, "form"];

/// The fields sealed on their own in a record: those of a waiting agent ([`AGENTS_OWN`]), where it has one.
fn own_fields(value: &Json) -> Vec<(String, &'static str)> {
    WAITING_AT
        .iter()
        .filter(|at| value.pointer(&format!("{at}/agent")).is_some_and(Json::is_object))
        .flat_map(|at| {
            AGENTS_OWN.iter().map(move |field| {
                let path = if *field == "form" {
                    format!("{at}/form")
                } else {
                    format!("{at}/agent/{field}")
                };
                (path, *field)
            })
        })
        .collect()
}

/// What a field of a record of `key` is sealed bound to.
fn field_bound(key: &str, field: &str) -> String {
    format!("{key}#{field}")
}

/// `value`, as a record of `key` is written: sealed when the installation keeps no values and holds some, else as
/// it is - a waiting agent's masked values sealed within it in either case, when there is a key.
pub(super) fn sealed(seal: Option<&Arc<dyn Seal>>, key: &str, value: &Json) -> Result<Json, String> {
    let Some(seal) = seal.filter(|_| holds_values(key)) else {
        return Ok(value.clone());
    };
    let mut value = value.clone();
    for (at, field) in own_fields(&value.clone()) {
        if let Some(own) = value
            .pointer_mut(&at)
            .filter(|v| !v.is_null() && v.get("sealed").is_none())
        {
            let text = seal.seal(&field_bound(key, field), own.to_string().as_bytes())?;
            *own = json!({ "sealed": text });
        }
    }
    if crate::keep_values::keeps() && !crate::files::share::holds_token(&value) {
        return Ok(value);
    }
    let text = seal.seal(key, value.to_string().as_bytes())?;
    Ok(json!({ "sealed": text }))
}

/// `value`, a record of `key` as read: opened when it was written sealed (nothing when it cannot be), else as it is -
/// and a waiting agent's masked values within it opened (nothing when they cannot be).
pub(super) fn opened(seal: Option<&Arc<dyn Seal>>, key: &str, value: Json) -> Json {
    let mut value = match value.get("sealed").and_then(Json::as_str) {
        None => value,
        Some(text) => seal
            .and_then(|s| s.open(key, text))
            .and_then(|plain| serde_json::from_slice(&plain).ok())
            .unwrap_or(Json::Null),
    };
    for (at, field) in own_fields(&value.clone()) {
        if let Some(own) = value.pointer_mut(&at)
            && let Some(text) = own.get("sealed").and_then(Json::as_str)
        {
            *own = seal
                .and_then(|s| s.open(&field_bound(key, field), text))
                .and_then(|plain| serde_json::from_slice(&plain).ok())
                .unwrap_or(Json::Null);
        }
    }
    value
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
    fn a_waiting_run_that_holds_a_link_s_token_is_sealed_even_when_values_are_kept() {
        crate::keep_values::on_this_thread(crate::keep_values::KeepValues::All);
        let seal: Arc<dyn Seal> = Arc::new(Backwards);
        let token = format!("odl_{}", "x".repeat(43));
        let value = json!({ "run": "1-1", "steps": [{ "result": { "url": format!("https://f.example/links/{token}/a.png") } }] });
        let kept = sealed(Some(&seal), "wait/abc", &value).unwrap();
        assert!(!kept.to_string().contains(&token), "{kept}");
        assert_eq!(opened(Some(&seal), "wait/abc", kept), value);
        let plain = json!({ "run": "1-1", "value": "kept as it is" });
        assert_eq!(sealed(Some(&seal), "wait/abc", &plain).unwrap(), plain);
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

    #[test]
    fn a_waiting_agents_masked_values_are_sealed_whatever_is_kept_and_opened_for_the_run() {
        let seal: Arc<dyn Seal> = Arc::new(Backwards);
        let values = json!({ "[email 1]": "mira@mail.example" });
        let record = json!({
            "run": "1-1",
            "waiting": {
                "form": { "title": "Approve send_reply?", "description": "send_reply with to: mira@mail.example" },
                "agent": { "conversation": ["Write to [email 1]"], "masked": true, "masked_values": values },
            },
        });
        for keep in [
            crate::keep_values::KeepValues::All,
            crate::keep_values::KeepValues::None,
        ] {
            crate::keep_values::on_this_thread(keep);
            let kept = sealed(Some(&seal), "wait/abc", &record).unwrap();
            assert!(!kept.to_string().contains("mira@"), "{kept}");
            assert_eq!(opened(Some(&seal), "wait/abc", kept.clone()), record);
            // An again/ record holds the wait record: its values are sealed there too, bound to it.
            let again = json!({ "again": true, "wait": record });
            let kept = sealed(Some(&seal), "again/abc", &again).unwrap();
            assert!(!kept.to_string().contains("mira@"), "{kept}");
            assert_eq!(opened(Some(&seal), "again/abc", kept), again);
        }
        crate::keep_values::on_this_thread(crate::keep_values::KeepValues::All);
        let kept = sealed(Some(&seal), "wait/abc", &record).unwrap();
        // The masked conversation is as it is; its values open as nothing elsewhere, or without the key.
        assert_eq!(kept["waiting"]["agent"]["conversation"][0], "Write to [email 1]");
        let moved = opened(Some(&seal), "wait/other", kept.clone());
        assert_eq!(moved["waiting"]["agent"]["masked_values"], Json::Null);
        assert_eq!(moved["waiting"]["form"], Json::Null);
        assert_eq!(
            opened(None, "wait/abc", kept)["waiting"]["agent"]["masked_values"],
            Json::Null
        );
        // A form or an approval step's page, with no agent waiting, is written as it was.
        let form = json!({ "run": "1-1", "waiting": { "form": { "title": "Your address?" } } });
        assert_eq!(sealed(Some(&seal), "wait/abc", &form).unwrap(), form);
    }
}
