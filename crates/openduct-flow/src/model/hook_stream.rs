// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A webhook's answer sent as it is written (`stream:` on the webhook trigger): the text of an `ai` or `agent` step,
//! as server-sent events or as the text alone in chunks, and how long the caller is held for it. A guarded answer is
//! never streamed: an agent with a guard, or a step a guard step comes after, is refused when the workflow is read.

use std::time::Duration;

use serde_json::Value as Json;

use super::{Kind, MAX_RESPOND_WITHIN, Step, Trigger, duration, text};

/// How a webhook's caller is sent an `ai` or `agent` step's text as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookStream {
    /// The step whose text is sent.
    pub step: String,
    /// As server-sent events (`text/event-stream`); otherwise the text alone, in chunks (`text/plain`).
    pub events: bool,
    /// How long the caller is held: as long as a respond step would hold it, unless this says; at most
    /// [`MAX_RESPOND_WITHIN`].
    pub within: Option<Duration>,
}

const SAID: &str = "webhook.stream: the step whose text is sent as it is written, as answer or \
                    { step: answer, as: events or text, within: 2m }";

/// `stream: answer` (as events), or `stream: { step: answer, as: events | text, within: 2m }`; none when absent.
pub(super) fn read(value: Option<&Json>) -> Result<Option<HookStream>, String> {
    let (step, way, within) = match value {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::String(step)) => (Some(step.as_str()), None, None),
        Some(Json::Object(s)) => {
            if let Some(k) = s.keys().find(|k| !["step", "as", "within"].contains(&k.as_str())) {
                return Err(format!("webhook.stream.{k}: not a setting (step, as, within)"));
            }
            (text(s.get("step")), text(s.get("as")), text(s.get("within")))
        }
        Some(_) => return Err(SAID.to_owned()),
    };
    let step = step
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| SAID.to_owned())?
        .to_owned();
    let events = match way.map(str::trim) {
        None | Some("events") => true,
        Some("text") => false,
        Some(other) => {
            return Err(format!(
                "webhook.stream.as: events (server-sent events) or text (the text alone), not {other:?}"
            ));
        }
    };
    let within = within
        .map(|t| {
            duration(t)
                .filter(|d| *d >= Duration::from_secs(1) && *d <= MAX_RESPOND_WITHIN)
                .ok_or_else(|| {
                    "webhook.stream.within: how long the caller waits, as 30s or 2m; at most 5m".to_owned()
                })
        })
        .transpose()?;
    Ok(Some(HookStream { step, events, within }))
}

/// The step a webhook streams is an `ai` or `agent` step of the workflow, not an agent with a guard, and no guard step
/// comes after it: a guarded answer is sent once it is checked, never as it is written.
pub(crate) fn check(trigger: &Trigger, steps: &[Step]) -> Result<(), String> {
    let Trigger::Webhook {
        stream: Some(stream), ..
    } = trigger
    else {
        return Ok(());
    };
    let name = &stream.step;
    let Some(step) = crate::chat::find(steps, name).filter(|s| crate::chat::is_ai(s)) else {
        return Err(format!(
            "trigger: webhook.stream: no ai or agent step is called {name:?}"
        ));
    };
    let checked = "its answer is sent once it is checked, never as it is written";
    if let Kind::Agent(agent) = &step.kind
        && agent.guard.is_some()
    {
        return Err(format!(
            "trigger: webhook.stream: {name:?} is an agent with a guard: {checked}"
        ));
    }
    // From the step at the top that holds it on: a guard step there may check what it writes.
    let from = steps
        .iter()
        .position(|s| crate::chat::find(std::slice::from_ref(s), name).is_some())
        .unwrap_or(0);
    if let Some(guard) = steps.get(from..).and_then(guard_in) {
        return Err(format!(
            "trigger: webhook.stream: the guard step {guard:?} comes after {name:?}: {checked}"
        ));
    }
    Ok(())
}

/// The first guard step in `steps`, in a branch, a loop or a case too.
fn guard_in(steps: &[Step]) -> Option<&str> {
    steps.iter().find_map(|s| match &s.kind {
        Kind::Guard(_) => Some(s.name.as_str()),
        Kind::If { then, otherwise, .. } => guard_in(then).or_else(|| guard_in(otherwise)),
        Kind::ForEach { steps, .. } => guard_in(steps),
        Kind::Parallel(_) | Kind::Repeat(_) => s.kind.held().into_iter().find_map(guard_in),
        Kind::Switch { cases, otherwise } => cases
            .iter()
            .find_map(|c| guard_in(&c.steps))
            .or_else(|| guard_in(otherwise)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use super::*;
    use crate::Workflow;

    #[test]
    fn a_stream_names_its_step_and_how_it_is_sent() {
        let short = read(Some(&json!("answer"))).unwrap().unwrap();
        assert_eq!(
            (short.step.as_str(), short.events, short.within),
            ("answer", true, None)
        );
        let text = read(Some(&json!({ "step": "answer", "as": "text", "within": "2m" })))
            .unwrap()
            .unwrap();
        assert_eq!(
            (text.events, text.within),
            (false, Some(Duration::from_secs(120)))
        );
        assert_eq!(read(None).unwrap(), None);
        for (wrong, said) in [
            (
                json!({ "step": "a", "as": "chunks" }),
                "events (server-sent events) or text",
            ),
            (json!({ "step": "a", "within": "10m" }), "at most 5m"),
            (
                json!({ "step": "a", "by": 1 }),
                "webhook.stream.by: not a setting",
            ),
            (json!({ "as": "text" }), "the step whose text is sent"),
            (json!(""), "the step whose text is sent"),
            (json!(3), "the step whose text is sent"),
        ] {
            let e = read(Some(&wrong)).unwrap_err();
            assert!(e.contains(said), "{wrong}: {e}");
        }
    }

    const ANSWER: &str = "  - name: answer\n    ai: { credential: model, prompt: \"{{ value.q }}\" }\n";
    const CHECK: &str = "  - name: check\n    guard: { text: \"{{ value.q }}\", mask: personal }\n";

    fn workflow(stream: &str, steps: &str) -> Result<Workflow, String> {
        Workflow::parse(&format!(
            "name: Ask\ntrigger:\n  webhook: {{ stream: {stream} }}\nsteps:\n{steps}"
        ))
    }

    #[test]
    fn only_an_unguarded_ai_or_agent_step_is_streamed() {
        workflow("answer", ANSWER).unwrap();
        workflow("{ step: answer, as: text }", ANSWER).unwrap();
        // In a branch too.
        let branched = format!(
            "  - name: which\n    if:\n      when: \"{{{{ value.n > 1 }}}}\"\n      then:\n{}",
            ANSWER
                .replace("\n  ", "\n        ")
                .replacen("  - ", "        - ", 1)
        );
        workflow("answer", &branched).unwrap();
        let e = workflow("other", ANSWER).unwrap_err();
        assert!(e.contains("no ai or agent step is called \"other\""), "{e}");
        let set = "  - { name: answer, set: { a: \"1\" } }\n";
        assert!(
            workflow("answer", set)
                .unwrap_err()
                .contains("no ai or agent step")
        );
        // A guard step after it may check what it writes: not streamed. One before it checks what came in.
        let e = workflow("answer", &format!("{ANSWER}{CHECK}")).unwrap_err();
        assert!(
            e.contains("the guard step \"check\" comes after \"answer\""),
            "{e}"
        );
        workflow("answer", &format!("{CHECK}{ANSWER}")).unwrap();
        // An agent with a guard: never streamed.
        let agent = "  - name: helper\n    agent:\n      credential: model\n      instructions: Answer briefly.\n      \
                     input: \"{{ value.q }}\"\n";
        workflow("helper", agent).unwrap();
        let guarded = format!("{agent}      guard: {{ mask: personal }}\n");
        let e = workflow("helper", &guarded).unwrap_err();
        assert!(e.contains("\"helper\" is an agent with a guard"), "{e}");
    }
}
