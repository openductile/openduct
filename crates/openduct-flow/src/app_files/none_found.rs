// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A list action whose service refuses a search that matches nothing (`none_found:` in its definition): an answer of
//! one of the statuses it names - and, when it says `when`, one of which that is true - is an empty list, not a
//! failed step. Any other refusal stays one: a wrong address answers 404 too.

use openduct_expr::{Compiled, Env, Value};
use serde::Deserialize;
use serde_json::Value as Json;

/// The statuses that are never "none found": not signed in, not allowed, too many requests.
const NEVER: [u64; 3] = [401, 403, 429];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoneFoundFile {
    status: Json,
    #[serde(default)]
    when: Option<String>,
}

/// The answers of a list action that mean nothing matched.
#[derive(Debug)]
pub struct NoneFound {
    /// The statuses the service gives such an answer, each a refusal's (400 to 599).
    pub statuses: Vec<u64>,
    /// What tells such an answer from another refusal of the same status: an expression over the answer.
    pub when: Option<Compiled>,
}

/// Reads an action's `none_found` as written, checked; `list` is whether the action has `items`.
pub(super) fn read(source: Option<&Json>, at: &str, list: bool) -> Result<Option<NoneFound>, String> {
    let Some(source) = source else {
        return Ok(None);
    };
    let shape = || format!("{at}: a record: status (a number or a list of them) and, to tell it apart, when");
    if !source.is_object() {
        return Err(shape());
    }
    let file: NoneFoundFile =
        serde_json::from_value(source.clone()).map_err(|e| format!("{}: {e}", shape()))?;
    if !list {
        return Err(format!(
            "{at}: for a list (an action with items): what it gives is the empty list"
        ));
    }
    let written = match &file.status {
        Json::Array(all) if !all.is_empty() => all.clone(),
        Json::Number(_) => vec![file.status.clone()],
        _ => return Err(format!("{at}.status: a status such as 404, or a list of them")),
    };
    let mut statuses = Vec::with_capacity(written.len());
    for s in &written {
        let Some(status) = s.as_u64().filter(|n| (400..=599).contains(n)) else {
            return Err(format!(
                "{at}.status: {s} is not a refusal's status (400 to 599): an answer below 400 is read by items"
            ));
        };
        if NEVER.contains(&status) {
            return Err(format!(
                "{at}.status: {status} is never none found: it says the request was not allowed, or came too often"
            ));
        }
        if !statuses.contains(&status) {
            statuses.push(status);
        }
    }
    let here = format!("{at}.when");
    let when = super::definition::expression(file.when.as_ref(), &here)?;
    super::reads::over_answer(when.as_ref(), &here)?;
    Ok(Some(NoneFound { statuses, when }))
}

impl NoneFound {
    /// Whether an answer of `status`, read through `env` as `error` reads it, means nothing matched. A `when` that
    /// cannot be worked out over the answer (a page of HTML, not the service's own refusal) is not true.
    pub(super) fn is(&self, status: u64, env: &Env<'_>) -> bool {
        self.statuses.contains(&status)
            && self
                .when
                .as_ref()
                .is_none_or(|w| matches!(w.evaluate(env), Ok(Value::Bool(true))))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use openduct_expr::Value;
    use serde_json::{Value as Json, json};

    use super::super::{AppDef, answer, request};
    use crate::apps::Credential;

    const REGISTRY: &str = r#"
app: registry_test
name: Registry
hosts: [api.registry.example]
base_url: https://api.registry.example
sign_in:
  - id: registry_test
    label: A key
    fields:
      - { name: key, label: The key, secret: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
error: "value.error.message"
actions:
  search:
    label: Search
    method: GET
    path: /devices
    query: { limit: "2" }
    items: value.results
    next: "value.more ? {'skip': string((page == null ? 0 : int(page.skip)) + 2)} : null"
    none_found: { status: 404, when: "value.error.message == 'No matches found!'" }
  search_any:
    label: Search, any 404 or 410
    method: GET
    path: /devices
    items: value.results
    none_found: { status: [404, 410] }
  list:
    label: List
    method: GET
    path: /devices
    items: value.results
  get:
    label: Get
    method: GET
    path: /devices/1
triggers:
  new_device:
    label: A new device
    poll: { action: search, id: item.id }
"#;

    fn key() -> Credential {
        Credential {
            kind: "registry_test".to_owned(),
            fields: [("key".to_owned(), "k1".to_owned())].into(),
        }
    }

    fn answered(
        app: &AppDef,
        action: &str,
        status: u64,
        body: Json,
        page: &Value,
    ) -> Result<super::super::Answer, String> {
        let (_, action) = app.action(Some(action)).unwrap();
        let got = Value::from_json(&json!({ "status": status, "headers": {}, "body": body }));
        answer(app, action, &key(), &Value::Null, &got, page)
    }

    fn none() -> Json {
        json!({ "error": { "code": "NOT_FOUND", "message": "No matches found!" } })
    }

    #[test]
    fn a_declared_status_whose_answer_says_so_is_an_empty_list() {
        let app = AppDef::parse(REGISTRY, "registry.yaml").unwrap();
        let got = answered(&app, "search", 404, none(), &Value::Null).unwrap();
        assert!(got.items.is_empty());
        assert!(matches!((got.next, got.result), (Value::Null, Value::Null)));
        // With no `when`, each status named is enough, whatever the answer holds.
        for status in [404, 410] {
            let got = answered(
                &app,
                "search_any",
                status,
                json!("<html>gone</html>"),
                &Value::Null,
            )
            .unwrap();
            assert!(got.items.is_empty() && matches!(got.next, Value::Null));
        }
    }

    #[test]
    fn a_declared_status_with_another_answer_is_still_a_refusal() {
        let app = AppDef::parse(REGISTRY, "registry.yaml").unwrap();
        let other = json!({ "error": { "code": "NOT_FOUND", "message": "No such endpoint" } });
        assert_eq!(
            answered(&app, "search", 404, other, &Value::Null).unwrap_err(),
            "Registry answered 404: No such endpoint"
        );
        // An answer `when` cannot be worked out over - a page of HTML, nothing at all - is one too.
        for body in [json!("<html>Not Found</html>"), Json::Null, json!([1, 2])] {
            let e = answered(&app, "search", 404, body, &Value::Null).unwrap_err();
            assert!(e.starts_with("Registry answered 404"), "{e}");
        }
    }

    #[test]
    fn a_status_not_declared_and_an_action_that_declares_none_are_unchanged() {
        let app = AppDef::parse(REGISTRY, "registry.yaml").unwrap();
        // The same words under another status.
        for status in [400, 410, 500] {
            assert_eq!(
                answered(&app, "search", status, none(), &Value::Null).unwrap_err(),
                format!("Registry answered {status}: No matches found!")
            );
        }
        // An action that says nothing of it: refused as ever, a list or not.
        for action in ["list", "get"] {
            assert_eq!(
                answered(&app, action, 404, none(), &Value::Null).unwrap_err(),
                "Registry answered 404: No matches found!"
            );
        }
        // An answer that is not a refusal is read by items, as ever.
        let found = json!({ "results": [{ "id": 1 }], "more": false });
        assert_eq!(
            answered(&app, "search", 200, found, &Value::Null)
                .unwrap()
                .items
                .len(),
            1
        );
    }

    #[test]
    fn pages_stop_at_an_answer_that_says_none_found() {
        let app = AppDef::parse(REGISTRY, "registry.yaml").unwrap();
        let (_, search) = app.action(Some("search")).unwrap();
        let full = json!({ "results": [{ "id": 1 }, { "id": 2 }], "more": true });
        let first = answered(&app, "search", 200, full, &Value::Null).unwrap();
        assert_eq!(first.items.len(), 2);
        let second = request(&app, search, &key(), &Value::Null, &first.next).unwrap();
        assert!(
            second.query.contains(&("skip".to_owned(), "2".to_owned())),
            "{:?}",
            second.query
        );
        // The page after the last: nothing more, no next page, and what was listed is kept by who follows the pages.
        let last = answered(&app, "search", 404, none(), &first.next).unwrap();
        assert!(last.items.is_empty());
        assert!(matches!(last.next, Value::Null));
        // A recording's replay follows the pages as a run does: the list ends there, with what the page before gave.
        let recorded = r#"
action: search
credential: { key: k1 }
exchanges:
  - sent: { url: "https://api.registry.example/devices", query: { limit: "2" } }
    answer: { body: { results: [{ id: 1 }, { id: 2 }], more: true } }
  - sent: { url: "https://api.registry.example/devices", query: { limit: "2", skip: "2" } }
    answer: { status: 404, body: { error: { code: NOT_FOUND, message: "No matches found!" } } }
result: [{ id: 1 }, { id: 2 }]
"#;
        super::super::recorded::check(&app, recorded, "pages.yaml").unwrap();
        // The first page itself: an empty list, and nothing asked after it.
        let nothing = r#"
action: search
credential: { key: k1 }
exchanges:
  - sent: { url: "https://api.registry.example/devices", query: { limit: "2" } }
    answer: { status: 404, body: { error: { code: NOT_FOUND, message: "No matches found!" } } }
result: []
"#;
        super::super::recorded::check(&app, nothing, "nothing.yaml").unwrap();
        // Another refusal on a later page fails the list, as on the first.
        let refused = recorded.replace("No matches found!", "No such endpoint");
        let e = super::super::recorded::check(&app, &refused, "refused.yaml").unwrap_err();
        assert!(e.contains("Registry answered 404: No such endpoint"), "{e}");
    }

    #[test]
    fn a_poll_that_lists_with_it_gets_no_items_and_keeps_what_it_had_seen() {
        use super::super::poll::{Polling, Seen};
        let app = AppDef::parse(REGISTRY, "registry.yaml").unwrap();
        let (_, trigger) = app.trigger(Some("new_device")).unwrap();
        let seen = Seen {
            items: vec![("1".to_owned(), String::new())],
            ..Seen::default()
        };
        let mut poll = Polling::new(&app, trigger, key(), &json!({}), "w", Some(&seen), 50, 0).unwrap();
        assert!(poll.request().unwrap().is_some());
        let refused = Value::from_json(&json!({ "status": 404, "headers": {}, "body": none() }));
        poll.answered(&refused).unwrap();
        assert!(poll.request().unwrap().is_none(), "nothing more is asked");
        let found = poll.finish(7).unwrap();
        assert!(found.runs.is_empty());
        assert_eq!(found.seen.items, seen.items);
        // Any other refusal fails the poll, as before.
        let mut poll = Polling::new(&app, trigger, key(), &json!({}), "w", Some(&seen), 50, 0).unwrap();
        let other = json!({ "status": 404, "headers": {}, "body": "<html>Not Found</html>" });
        let e = poll.answered(&Value::from_json(&other)).unwrap_err();
        assert!(e.starts_with("Registry answered 404"), "{e}");
    }

    #[test]
    fn a_none_found_written_wrong_is_refused_with_where_it_is() {
        let wrong = |to: &str| {
            let from = "none_found: { status: 404, when: \"value.error.message == 'No matches found!'\" }";
            assert!(REGISTRY.contains(from));
            AppDef::parse(&REGISTRY.replace(from, to), "registry.yaml").unwrap_err()
        };
        let at = "registry.yaml: actions.search.none_found";
        for (written, said) in [
            ("none_found: 404", "a record: status (a number or a list of them)"),
            ("none_found: { when: \"true\" }", "missing field `status`"),
            (
                "none_found: { status: 404, unless: \"true\" }",
                "unknown field `unless`",
            ),
            (
                "none_found: { status: \"404\" }",
                ".status: a status such as 404, or a list of them",
            ),
            (
                "none_found: { status: [] }",
                ".status: a status such as 404, or a list of them",
            ),
            (
                "none_found: { status: 200 }",
                ".status: 200 is not a refusal's status (400 to 599)",
            ),
            (
                "none_found: { status: [404, 4.5] }",
                ".status: 4.5 is not a refusal's status",
            ),
            (
                "none_found: { status: [404, 401] }",
                ".status: 401 is never none found",
            ),
            ("none_found: { status: 429 }", ".status: 429 is never none found"),
            ("none_found: { status: 404, when: \"value.(\" }", ".when: "),
            (
                "none_found: { status: 404, when: \"credential.key == 'k1'\" }",
                ".when: reads credential",
            ),
        ] {
            let e = wrong(written);
            assert!(e.starts_with(at) && e.contains(said), "{written}: {e}");
        }
        // Only a list has an empty list to give.
        let e = AppDef::parse(
            &REGISTRY.replace(
                "path: /devices/1",
                "path: /devices/1\n    none_found: { status: 404 }",
            ),
            "registry.yaml",
        )
        .unwrap_err();
        assert_eq!(
            e,
            "registry.yaml: actions.get.none_found: for a list (an action with items): what it gives is the empty list"
        );
    }
}
