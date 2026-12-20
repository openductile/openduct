// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A late press: the address of a form or an approval whose run has gone on - answered, or expired - opened from an
//! old button in a messenger or an e-mail. It gets a page that says so in plain words, never an answer taken and
//! never an address that seems never to have been: "Approved by anna@example.com at 14:03 UTC on Sat 19 Dec", or
//! "This request expired at 16:00 UTC on Sat 19 Dec". The decision is shown only to the people the approval names,
//! signed in (to anyone of its workspace signed in, when it names nobody); to others, only that it is closed. The
//! press is written in the workspace's audit log - who, when, from where - for the run's record.

use hyper::{Method, StatusCode};
use openduct_flow::waits::Closed;
use serde_json::json;

use crate::State;
use crate::form_page::{html, message_page};
use crate::http::{Answer, Call};

/// What the page says: its heading and its words.
pub(crate) fn said(closed: &Closed, shown: bool) -> (String, String) {
    if !shown {
        return (
            "This request is closed".to_owned(),
            "It has had its answer, or its time ran out: nothing more is taken here.".to_owned(),
        );
    }
    let when = openduct_flow::working_hours::shown_in(closed.at, &closed.zone);
    if closed.by == "timeout" {
        return (
            closed.title.clone(),
            format!(
                "This request expired at {when}: nobody answered it in time. An answer now changes nothing."
            ),
        );
    }
    let who = closed
        .answered_by
        .as_deref()
        .map(|w| format!(" by {w}"))
        .unwrap_or_default();
    let what = match (closed.kind.as_str(), closed.decision.as_str()) {
        ("approval", "approved") => "Approved".to_owned(),
        ("approval", "rejected") => "Rejected".to_owned(),
        ("approval", other) if !other.is_empty() => format!("Answered {other:?}"),
        _ => "Answered".to_owned(),
    };
    (
        closed.title.clone(),
        format!("{what}{who} at {when}. It has had its answer: another now changes nothing."),
    )
}

/// Whether the person signed in as `email` may see what it came to.
pub(crate) fn may_see(closed: &Closed, email: Option<&str>) -> bool {
    match email {
        Some(e) => closed.approvers.is_empty() || closed.approvers.iter().any(|a| a.eq_ignore_ascii_case(e)),
        None => false,
    }
}

/// The page for a late press on the address of `closed`, written in the audit log.
pub(crate) async fn page(state: &State, call: &Call, closed: &Closed) -> Answer {
    let by = crate::forms::answerer(state, call, &closed.workflow).await;
    let shown = may_see(closed, by.as_deref());
    // A press: an answer sent, or a button's address (its choice made) opened.
    let pressed = call.method == Method::POST || call.query.contains("choice=");
    if pressed {
        note(state, call, closed, by.as_deref()).await;
    }
    let (heading, text) = said(closed, shown);
    let status = if call.method == Method::POST {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    html(status, message_page(&heading, &text))
}

/// The late press, in the workspace's audit log: the run, the step, who (when signed in) and from where.
async fn note(state: &State, call: &Call, closed: &Closed, by: Option<&str>) {
    let Some(workflow) = state.model.workflows.get(&closed.workflow).await else {
        return;
    };
    let entry = json!({
        "action": "run.late-press",
        "target": { "kind": "run", "id": closed.run, "workflow": closed.workflow, "name": workflow.name, "step": closed.step },
        "by": match by {
            Some(email) => json!({ "kind": "person", "email": email }),
            None => json!({ "kind": "someone", "email": null }),
        },
        "said": { "closed": if closed.by == "timeout" { "expired" } else { "answered" } },
    });
    crate::audit::outside(state, &workflow.workspace, call, entry).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closed(by: &str, decision: &str) -> Closed {
        Closed {
            workflow: "w".to_owned(),
            run: "0-1".to_owned(),
            step: "decide".to_owned(),
            kind: "approval".to_owned(),
            title: "Reply to Ada?".to_owned(),
            by: by.to_owned(),
            decision: decision.to_owned(),
            answered_by: Some("anna@example.com".to_owned()),
            // Sat 19 Dec 2026, 14:03 UTC.
            at: 1_797_688_980_000,
            approvers: vec!["anna@example.com".to_owned(), "lead@example.com".to_owned()],
            zone: "UTC".to_owned(),
        }
    }

    #[test]
    fn a_late_press_is_told_what_it_came_to_when_it_is_one_of_the_approvers_and_only_that_it_is_closed_else()
    {
        let answered = closed("answer", "approved");
        assert!(may_see(&answered, Some("Lead@Example.com")));
        assert!(!may_see(&answered, Some("someone@example.com")));
        assert!(!may_see(&answered, None), "not signed in");
        let (heading, text) = said(&answered, true);
        assert_eq!(heading, "Reply to Ada?");
        assert_eq!(
            text,
            "Approved by anna@example.com at 14:03 UTC on Sat 19 Dec. It has had its answer: another now changes nothing."
        );
        let (heading, text) = said(&answered, false);
        assert_eq!(heading, "This request is closed");
        assert!(!text.contains("anna") && !text.contains("Approved"), "{text}");
        let expired = closed("timeout", "");
        assert_eq!(
            said(&expired, true).1,
            "This request expired at 14:03 UTC on Sat 19 Dec: nobody answered it in time. An answer now changes nothing."
        );
        assert!(
            said(&closed("answer", "rejected"), true)
                .1
                .starts_with("Rejected by anna@example.com")
        );
        // An approval that names nobody: anyone of its workspace signed in sees it.
        let open = Closed {
            approvers: Vec::new(),
            ..answered
        };
        assert!(may_see(&open, Some("someone@example.com")) && !may_see(&open, None));
    }
}
