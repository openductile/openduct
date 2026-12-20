// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a step has besides its kind and its tries, kept beside the workflow's steps by the step's name: a
//! fingerprint of its settings - a run taken up again after a crash, or run again from its failed step, takes a
//! finished step from its journal only while its settings are what they were - and whether its requests carry a key
//! that lets a service see a repeat for what it is (`idempotency_key`).

use serde_json::{Map, Value as Json};

use super::Kind;

/// What a step has besides its kind and its tries.
#[derive(Debug, Clone, Default)]
pub(crate) struct StepMore {
    /// A fingerprint of its settings as written: 16 hex digits.
    pub(crate) print: String,
    /// `idempotency_key: false`: its requests carry no `Idempotency-Key`.
    pub(crate) no_key: bool,
    /// `off: true`: switched off - kept in the workflow, checked as any step, and passed by in every run.
    pub(crate) off: bool,
    /// `retry: {after_may_have_arrived: true}`: tried again even when its request may have arrived.
    pub(crate) after_may_have_arrived: bool,
    /// `on_shape_change`: what a run does when this step's answer has changed shape, where the step says.
    pub(crate) on_shape_change: Option<crate::shape_change::Mode>,
}

/// What a step written as `source` has besides its kind and its tries.
pub(super) fn more(source: &Map<String, Json>, kind: &Kind, at: &str) -> Result<StepMore, String> {
    Ok(StepMore {
        print: print_of(source),
        no_key: no_key(source, kind, at)?,
        off: switched_off(source, at)?,
        after_may_have_arrived: super::retry::after_may_have_arrived(source, at)?,
        on_shape_change: crate::shape_change::Mode::read(
            source.get("on_shape_change"),
            &format!("{at}.on_shape_change"),
        )?,
    })
}

/// `off: true` switches a step off; `off: false`, or no `off`, leaves it on.
fn switched_off(source: &Map<String, Json>, at: &str) -> Result<bool, String> {
    match source.get("off") {
        None => Ok(false),
        Some(Json::Bool(off)) => Ok(*off),
        Some(_) => Err(format!("{at}.off: true or false")),
    }
}

/// The fingerprint of a step's settings as written. What undoes it (`undo`) is left out: it changes nothing the step
/// itself does; and so are the steps a step holds (a branch's, a loop's, a case's), which have their own.
pub(super) fn print_of(source: &Map<String, Json>) -> String {
    let kept: Map<String, Json> = source
        .iter()
        .filter(|(k, _)| k.as_str() != "undo")
        .map(|(k, v)| (k.clone(), without_steps(v)))
        .collect();
    let text = Json::Object(kept).to_string();
    let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    digest
        .as_ref()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A step kind's settings without the steps it holds: `then` and `else`, `steps`, a list `default`, and the steps of
/// each of its `cases`, `categories` and `branches`.
fn without_steps(settings: &Json) -> Json {
    let Json::Object(fields) = settings else {
        return settings.clone();
    };
    let mut out = Map::new();
    for (k, v) in fields {
        match (k.as_str(), v) {
            ("then" | "else" | "steps", _) | ("default", Json::Array(_)) => {}
            ("cases" | "categories" | "branches", Json::Array(list)) => {
                let list = list.iter().map(without_steps).collect();
                out.insert(k.clone(), Json::Array(list));
            }
            // Branches by name: each one's steps.
            ("branches", Json::Object(named)) => {
                let named = named.keys().map(|n| (n.clone(), Json::Null)).collect();
                out.insert(k.clone(), Json::Object(named));
            }
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Json::Object(out)
}

/// `idempotency_key` among a step's settings: whether its requests go without a key. Only a step that sends a
/// request of its own - `http`, or an app's action - takes it.
pub(super) fn no_key(fields: &Map<String, Json>, kind: &Kind, at: &str) -> Result<bool, String> {
    let Some(given) = fields.get("idempotency_key") else {
        return Ok(false);
    };
    if !matches!(kind, Kind::Http(_) | Kind::Defined(_)) {
        return Err(format!(
            "{at}.idempotency_key: only an http step or an app's action sends a key with its request"
        ));
    }
    match given {
        Json::Bool(sends) => Ok(!sends),
        _ => Err(format!(
            "{at}.idempotency_key: true (the default: a POST or PATCH carries the key) or false"
        )),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn of(text: &str) -> String {
        print_of(serde_json::from_str::<Json>(text).unwrap().as_object().unwrap())
    }

    #[test]
    fn a_fingerprint_changes_with_the_settings_and_not_with_the_undo() {
        let a = of(r#"{"name":"pay","http":{"method":"POST","url":"https://x/pay"}}"#);
        assert_eq!(a.len(), 16);
        assert_eq!(
            a,
            of(r#"{"name":"pay","http":{"method":"POST","url":"https://x/pay"}}"#)
        );
        assert_ne!(
            a,
            of(r#"{"name":"pay","http":{"method":"POST","url":"https://x/pay2"}}"#)
        );
        assert_eq!(
            a,
            of(
                r#"{"name":"pay","http":{"method":"POST","url":"https://x/pay"},"undo":{"name":"refund","set":{"a":"1"}}}"#
            )
        );
    }

    #[test]
    fn a_branch_s_fingerprint_is_of_its_own_settings_not_of_the_steps_it_holds() {
        let big = of(r#"{"name":"big","if":{"when":"value.n > 1","then":[{"name":"a","set":{"x":"1"}}]}}"#);
        assert_eq!(
            big,
            of(r#"{"name":"big","if":{"when":"value.n > 1","then":[{"name":"a","set":{"x":"2"}}]}}"#)
        );
        assert_ne!(
            big,
            of(r#"{"name":"big","if":{"when":"value.n > 2","then":[{"name":"a","set":{"x":"1"}}]}}"#)
        );
        let case = |when: &str, x: &str| {
            of(&format!(
                r#"{{"name":"s","switch":{{"cases":[{{"when":"{when}","steps":[{{"name":"a","set":{{"x":"{x}"}}}}]}}]}}}}"#
            ))
        };
        assert_eq!(case("true", "1"), case("true", "2"));
        assert_ne!(case("true", "1"), case("false", "1"));
    }
}
