// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent that waits for a person. In a workflow's own run, a call of a tool its `approve` names stops the run as
//! an approval step does: kept on the log - through restarts, on any node - with its page and one-time address, for
//! as long as the approval may take (7 days unless `approve` says). The person's answer takes the run up again at the
//! same turn: approved, the call is made; refused, or unanswered in time, the model is told why and the call is not
//! made. With `approve.via`, each call is asked in a messenger or by e-mail too, its buttons opening the page. Where the agent's turns stood - its conversation, the calls of the turn not made yet, its counts - is kept
//! with the waiting run ([`Held`]); its MCP servers and browsers are opened again when it goes on.
//!
//! Where a run cannot stop to wait - a test run, a preview, a workflow run by another, an agent used as a tool, a
//! workflow started by a topic - each such call is asked as an agent's command is ([`crate::approval`]): in the
//! studio, for 15 minutes.

use std::collections::BTreeMap;
use std::time::Duration;

use openduct_expr::{Env, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::{Kept, Tool, wire};
use crate::run::Effects;
use crate::waits::{OnTimeout, Waiting};

/// How long a run waits for a person to approve an agent's call when `approve` does not say.
pub const WAIT: Duration = crate::forms::TIMEOUT;

/// How a run waits for a person to approve an agent's call: for how long, and the approval's page (its title, if
/// `approve` gives one, and who alone may answer it).
#[derive(Debug, Clone)]
pub struct ApproveWait {
    pub timeout: Duration,
    pub form: crate::forms::FormSpec,
    /// Whether `approve` gave the page's title: otherwise it names the tool.
    pub titled: bool,
    /// Where each call is also asked: a messenger or e-mail (`approve.via`), with Approve and Reject buttons that open
    /// its page ([`crate::messenger_wait`]) - or, with `answer: in_chat`, that answer in the chat.
    pub via: Option<Box<crate::messenger_wait::Via>>,
    /// The call's arguments its message shows, by name (`approve.show`): none unless named.
    pub show: Vec<crate::messenger_wait::show::Show>,
}

/// How an agent's calls of the tools its `approve` names are asked.
pub(crate) enum Approvals {
    /// Each asked as an agent's command is: in the studio, held in memory for 15 minutes.
    Ask,
    /// The run stops to wait for each; going on from a wait, where the agent stood and the person's answer.
    Park(Option<Box<Resumed>>),
}

/// An agent going on from a wait: where its turns stood, and the answer.
pub(crate) struct Resumed {
    pub held: Held,
    pub decision: Decision,
}

/// A person's answer to an agent's call, as an approval's result says it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Decision {
    pub approved: bool,
    pub comment: String,
    pub by: Option<String>,
    pub waited_ms: u64,
    pub timed_out: bool,
    /// The arguments its message showed, by name: the run's history says what the person saw.
    pub shown: Vec<String>,
}

impl Resumed {
    /// A waiting agent's run going on: where the agent stood, kept with the run, and the person's answer.
    pub(crate) fn of(answer: crate::run::pause::Answer) -> Result<Self, String> {
        let held = answer
            .agent
            .ok_or_else(|| "the run waited, but where its agent stood was not kept".to_owned())?;
        let mut held: Held =
            serde_json::from_value(held).map_err(|e| format!("where the agent stood: {e}"))?;
        held.restore()?;
        let result: Json = serde_json::from_str(&answer.result.to_json()).unwrap_or(Json::Null);
        let mut decision = Decision::of(&result, answer.waited_ms);
        decision.shown = std::mem::take(&mut held.shown);
        Ok(Self { held, decision })
    }
}

impl Decision {
    /// From an approval's result (`approved`, `comment`, `answered_by`, `timed_out`).
    pub(crate) fn of(result: &Json, waited_ms: u64) -> Self {
        let text = |name: &str| result.get(name).and_then(Json::as_str).map(str::to_owned);
        Self {
            approved: result.get("approved").and_then(Json::as_bool) == Some(true),
            comment: text("comment").unwrap_or_default(),
            by: text("answered_by"),
            waited_ms,
            timed_out: result.get("timed_out").and_then(Json::as_bool) == Some(true),
            shown: Vec::new(),
        }
    }

    /// Why the call is not made, as the model reads it.
    pub(crate) fn why_not(&self) -> String {
        let said = if self.comment.trim().is_empty() {
            String::new()
        } else {
            format!(" They said: {}", self.comment.trim())
        };
        if self.timed_out {
            "nobody approved this call in the time it waited: it was not run".to_owned()
        } else {
            format!("a person refused this call: it was not run.{said}")
        }
    }

    /// What the call's record says of it.
    pub(crate) fn record(&self) -> Json {
        let mut r = json!({ "approved": self.approved, "waited_ms": self.waited_ms });
        if let Some(by) = &self.by {
            crate::apps::put(&mut r, "answered_by", json!(by));
        }
        if !self.comment.is_empty() {
            crate::apps::put(&mut r, "comment", json!(self.comment));
        }
        if self.timed_out {
            crate::apps::put(&mut r, "timed_out", Json::Bool(true));
        }
        if !self.shown.is_empty() {
            crate::apps::put(&mut r, "shown", json!(self.shown));
        }
        r
    }
}

/// A tool call kept while its run waits: as the model made it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct HeldCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

impl From<&wire::Call> for HeldCall {
    fn from(c: &wire::Call) -> Self {
        Self {
            id: c.id.clone(),
            name: c.name.clone(),
            arguments: c.arguments.clone(),
            refused: c.refused.clone(),
        }
    }
}

impl From<HeldCall> for wire::Call {
    fn from(c: HeldCall) -> Self {
        Self {
            id: c.id,
            name: c.name,
            arguments: c.arguments,
            refused: c.refused,
        }
    }
}

/// Where an agent's turns stood when its run stopped to wait for a person: kept with the waiting run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Held {
    /// Everything the model has been sent and has said, to the turn that waits.
    pub conversation: Vec<Json>,
    /// Where this run's own part of the conversation starts (after what memory gave it).
    pub said_from: usize,
    pub input: String,
    pub turn: u32,
    /// The calls of the turn not made yet: the one waiting first.
    pub calls: Vec<HeldCall>,
    /// The record so far: turns, calls, transcript, tokens.
    pub kept: Json,
    /// How long the agent had run, waits left out.
    pub ms: u64,
    pub finish: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Whether its conversation, input, calls and record are kept masked, as the model was shown them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub masked: bool,
    /// The values they mask, by placeholder, to put back when the run goes on: the wait's store seals them with the
    /// studio's key ([`MASKED_VALUES`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub masked_values: Option<BTreeMap<String, String>>,
    /// The agent's guard's verdict on its input - it passed, and what the check found, as the step's record says it
    /// (kinds and places, never a value) - taken as it is when the run goes on: the input is not checked again, so a
    /// topic judged by a model is judged once, and the call a person approved is not refused afterwards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<Json>,
    /// The call's arguments the person was shown in the message, by name (`approve.show`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shown: Vec<String>,
}

/// The field a waiting agent's masked values are kept in: what the wait's store seals within its record.
pub const MASKED_VALUES: &str = "masked_values";

impl Held {
    /// Where an agent stands, to keep with its waiting run: its time so far (`ms`) beside it. `mask`: kept masked as
    /// the model was shown it (the installation masks its model calls), the values beside it.
    pub(super) fn of(
        stood: Stood,
        input: &str,
        ms: u64,
        mask: bool,
        guard: Option<Json>,
    ) -> Result<Self, String> {
        let mut held = Self {
            conversation: stood.conversation,
            said_from: stood.said_from,
            input: input.to_owned(),
            turn: stood.turn,
            calls: stood.calls.iter().map(HeldCall::from).collect(),
            kept: serde_json::to_value(&stood.kept).map_err(|e| e.to_string())?,
            ms,
            finish: stood
                .last
                .as_ref()
                .map_or_else(|| "tool_calls".to_owned(), |r| r.finish.clone()),
            model: stood.last.and_then(|r| r.model),
            masked: false,
            masked_values: None,
            guard,
            shown: Vec::new(),
        };
        if mask {
            let mut masker = crate::masking::Masker::new();
            let mut parts = held.parts()?;
            masker.mask_kept(&mut parts);
            held.set_parts(parts)?;
            held.masked = true;
            held.masked_values = Some(masker.values());
        }
        Ok(held)
    }

    /// What is kept masked: its conversation, input, calls and record, as one, so a value has one placeholder in all.
    fn parts(&self) -> Result<Json, String> {
        Ok(json!([
            self.conversation,
            self.input,
            serde_json::to_value(&self.calls).map_err(|e| e.to_string())?,
            self.kept,
        ]))
    }

    fn set_parts(&mut self, parts: Json) -> Result<(), String> {
        let Json::Array(mut parts) = parts else {
            return Err("where the agent stood: its parts".to_owned());
        };
        if parts.len() != 4 {
            return Err("where the agent stood: its parts".to_owned());
        }
        self.kept = parts.pop().unwrap_or(Json::Null);
        self.calls = serde_json::from_value(parts.pop().unwrap_or(Json::Null))
            .map_err(|e| format!("where the agent stood: {e}"))?;
        self.input = parts
            .pop()
            .and_then(|i| i.as_str().map(str::to_owned))
            .unwrap_or_default();
        self.conversation = match parts.pop() {
            Some(Json::Array(c)) => c,
            _ => Vec::new(),
        };
        Ok(())
    }

    /// Its values put back, when it was kept masked: as the run had them.
    pub(crate) fn restore(&mut self) -> Result<(), String> {
        if !self.masked {
            return Ok(());
        }
        let Some(values) = self.masked_values.take() else {
            return Err(
                "the values this waiting agent's conversation was kept with could not be opened (were they \
                        sealed with another studio key?)"
                    .to_owned(),
            );
        };
        let masker = crate::masking::Masker::with_values(values);
        let mut parts = self.parts()?;
        masker.restore_kept(&mut parts);
        self.set_parts(parts)?;
        self.masked = false;
        Ok(())
    }

    /// Where the agent stood, to go on from: its values put back, when it was kept masked.
    pub(super) fn stood(mut self) -> Result<Stood, String> {
        self.restore()?;
        Ok(Stood {
            conversation: self.conversation,
            kept: serde_json::from_value(self.kept).map_err(|e| format!("where the agent stood: {e}"))?,
            said_from: self.said_from,
            turn: self.turn,
            calls: self.calls.into_iter().map(wire::Call::from).collect(),
            last: Some(wire::Reply {
                text: String::new(),
                calls: Vec::new(),
                thinking: Vec::new(),
                finish: self.finish,
                prompt_tokens: None,
                completion_tokens: None,
                cache_read: 0,
                cache_write: 0,
                model: self.model,
            }),
        })
    }
}

/// Where an agent's turns stand, as its loop has them: its conversation, its record so far, the calls of its turn
/// not made yet, and the model's last reply.
pub(super) struct Stood {
    pub conversation: Vec<Json>,
    pub kept: Kept,
    pub said_from: usize,
    pub turn: u32,
    pub calls: Vec<wire::Call>,
    pub last: Option<wire::Reply>,
}

/// What a person is asked to approve: the tool, its kind and where it acts, and its arguments.
pub(crate) struct Asked {
    pub tool: String,
    pub kind: String,
    pub place: String,
    pub arguments: Json,
}

impl Asked {
    pub(super) fn of(tool: &dyn Tool, args: &Json) -> Self {
        Self {
            tool: tool.spec().name.clone(),
            kind: tool.kind().to_owned(),
            place: tool.place(),
            arguments: args.clone(),
        }
    }
}

/// An agent that stopped to wait: where it stood, and the call a person is asked about.
pub(crate) struct Parked {
    pub held: Held,
    pub asked: Asked,
}

/// What a person is shown of a call: its approval's page, and the message `approve.via` sends.
pub(crate) struct Shown {
    pub page: crate::forms::Form,
    pub notice: crate::forms::Form,
}

/// The call's page - the agent's own title (or one naming the tool), and what would run - and its message: the same
/// title and the agent's own words, naming the tool and where it acts, but not its arguments unless `approve.show`
/// names some. The arguments may hold what the run read (a customer's details, an address): they are shown on the
/// page, behind its link, and in the message only the fields named - the values the call runs with.
pub(crate) fn shown(wait: &ApproveWait, env: &Env<'_>, asked: &Asked) -> Result<Shown, String> {
    let form = wait.form.render(env)?;
    let mut notice = form.clone();
    let page = page(wait, form, asked);
    notice.title.clone_from(&page.title);
    let in_chat = wait.via.as_ref().is_some_and(|v| v.in_chat);
    let fields = crate::messenger_wait::show::lines(&wait.show, &asked.arguments, env)?;
    let what = match (fields.is_empty(), in_chat) {
        (true, false) => format!(
            "An AI agent asks to run {} ({}, on {}). What it would run is on the page each button opens.",
            asked.tool, asked.kind, asked.place
        ),
        (true, true) => format!(
            "An AI agent asks to run {} ({}, on {}).",
            asked.tool, asked.kind, asked.place
        ),
        (false, _) => format!(
            "{fields}\n\n(An AI agent asks to run {} on {}.)",
            asked.tool, asked.place
        ),
    };
    notice.description = if notice.description.trim().is_empty() {
        what
    } else {
        format!("{}\n\n{what}", notice.description)
    };
    Ok(Shown { page, notice })
}

/// What the run waits for: a person's answer on the approval's page, until its time runs out - when the agent is
/// told nobody answered, and goes on. `sent` is what the messenger answered, when the call was asked there too.
pub(crate) fn waiting(
    step: &str,
    token: String,
    wait: &ApproveWait,
    page: &crate::forms::Form,
    (sent, asked): (Option<Json>, Option<Box<crate::messenger_wait::Asked>>),
    parked: &Parked,
) -> Result<Waiting, String> {
    let now = crate::runner::now_ms();
    Ok(Waiting {
        step: step.to_owned(),
        kind: "approval".to_owned(),
        token,
        form: Some(page.to_json()),
        until: now.saturating_add(i64::try_from(wait.timeout.as_millis()).unwrap_or(i64::MAX)),
        on_timeout: OnTimeout::Continue,
        since: now,
        sent,
        asked,
        within: Vec::new(),
        agent: Some(serde_json::to_value(&parked.held).map_err(|e| e.to_string())?),
        held: None,
    })
}

/// The approval's page for a call: the agent's own title (or one naming the tool), and what would run.
fn page(wait: &ApproveWait, mut form: crate::forms::Form, asked: &Asked) -> crate::forms::Form {
    if !wait.titled {
        form.title = format!("Approve {}?", asked.tool);
    }
    let arguments = serde_json::to_string_pretty(&asked.arguments).unwrap_or_default();
    let what = format!(
        "An AI agent asks to run {} ({}, on {}) with:\n{}\n\nApproved, the call runs and the agent goes on. Refused, it \
         does not run, and the agent is told - with your comment, if you give one.",
        asked.tool,
        asked.kind,
        asked.place,
        super::cut(&arguments, 2_000)
    );
    form.description = if form.description.trim().is_empty() {
        what
    } else {
        format!("{}\n\n{what}", form.description)
    };
    form
}

/// A person's yes before a call of a tool the agent's `approve` names, asked as an agent's command is
/// ([`crate::approval`]): refused, unanswered in time, or nobody to ask (a test run, a preview) - why it does not run.
pub(super) async fn ask(
    effects: &dyn Effects,
    workflow: &str,
    tool: &dyn Tool,
    args: &Json,
) -> Result<(), String> {
    use crate::approval::{APPROVAL_TIME, Ask};
    let name = &tool.spec().name;
    let ask = Ask {
        workflow: workflow.to_owned(),
        tool: name.clone(),
        kind: tool.kind().to_owned(),
        what: super::cut(&format!("{name}({args})"), super::SHOWN_IN_RECORD),
        place: tool.place(),
    };
    match tokio::time::timeout(APPROVAL_TIME, effects.approve(ask)).await {
        Ok(Ok(Value::Bool(true))) => Ok(()),
        Ok(Ok(_)) => Err("a person refused this call: it was not run".to_owned()),
        Ok(Err(e)) => Err(format!("this call needs a person's approval first: {e}")),
        Err(_) => Err(format!(
            "nobody approved this call within {} minutes: it was not run",
            APPROVAL_TIME.as_secs() / 60
        )),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn standing(said: &str) -> Stood {
        Stood {
            conversation: vec![
                json!({ "role": "user", "content": said }),
                json!({ "role": "assistant", "content": null, "tool_calls": [{ "id": "c1", "type": "function",
                    "function": { "name": "send_reply", "arguments": "{\"to\":\"mira@mail.example\"}" } }] }),
            ],
            kept: Kept::default(),
            said_from: 0,
            turn: 1,
            calls: vec![wire::Call {
                id: "c1".to_owned(),
                name: "send_reply".to_owned(),
                arguments: "{\"to\":\"mira@mail.example\"}".to_owned(),
                refused: None,
            }],
            last: None,
        }
    }

    #[test]
    fn a_waiting_agent_is_kept_as_the_model_was_shown_it_and_goes_on_with_its_values() {
        let said = "Write to mira@mail.example about A-1";
        let held = Held::of(standing(said), said, 10, true, None).unwrap();
        let kept = serde_json::to_value(&held).unwrap();
        let values = kept.get(MASKED_VALUES).cloned().unwrap();
        let mut shown = kept.clone();
        shown.as_object_mut().unwrap().remove(MASKED_VALUES);
        assert!(!shown.to_string().contains("mira@"), "{shown}");
        assert_eq!(held.input, "Write to [email 1] about A-1");
        assert_eq!(values, json!({ "[email 1]": "mira@mail.example" }));
        // Going on, the values are put back: the approved call runs with them.
        let stood = held.stood().unwrap();
        assert_eq!(stood.conversation[0]["content"], said);
        assert_eq!(stood.calls[0].arguments, "{\"to\":\"mira@mail.example\"}");
        // Values that cannot be opened stop it, saying so, rather than going on with placeholders.
        let mut lost: Held = serde_json::from_value(kept).unwrap();
        lost.masked_values = None;
        assert!(lost.stood().err().unwrap().contains("could not be opened"));
        // An installation that sends its model calls unmasked keeps them as the model was shown them: as they are.
        let plain = Held::of(standing(said), said, 10, false, None).unwrap();
        assert!(!plain.masked && plain.masked_values.is_none());
        assert_eq!(plain.input, said);
    }

    #[test]
    fn an_answer_is_read_as_a_decision_and_said_to_the_model_and_the_record() {
        let refused = Decision::of(
            &json!({ "approved": false, "comment": "Too much.", "answered_by": "ana@shop.example", "timed_out": false }),
            90,
        );
        assert_eq!(
            refused.why_not(),
            "a person refused this call: it was not run. They said: Too much."
        );
        assert_eq!(
            refused.record(),
            json!({ "approved": false, "waited_ms": 90, "answered_by": "ana@shop.example", "comment": "Too much." })
        );
        let late = Decision::of(
            &json!({ "approved": false, "decision": "timed_out", "timed_out": true }),
            7,
        );
        assert!(late.why_not().starts_with("nobody approved this call"));
        assert_eq!(late.record()["timed_out"], true);
        assert!(Decision::of(&json!({ "approved": true }), 1).approved);
    }

    #[test]
    fn a_held_agent_reads_back_as_it_was_kept() {
        let held = Held {
            conversation: vec![json!({ "role": "user", "content": "Refund A-1" })],
            said_from: 0,
            input: "Refund A-1".to_owned(),
            turn: 2,
            calls: vec![HeldCall {
                id: "c1".to_owned(),
                name: "refund".to_owned(),
                arguments: "{}".to_owned(),
                refused: None,
            }],
            kept: json!({ "calls_made": 1 }),
            ms: 1_200,
            finish: "tool_calls".to_owned(),
            model: Some("small-1".to_owned()),
            masked: false,
            masked_values: None,
            guard: Some(json!({ "passed": true, "refused": [], "found": [], "masked": 0 })),
            shown: vec!["title".to_owned()],
        };
        let back: Held = serde_json::from_value(serde_json::to_value(&held).unwrap()).unwrap();
        assert_eq!(
            (back.turn, back.calls[0].name.as_str(), back.ms),
            (2, "refund", 1_200)
        );
        assert_eq!(
            back.guard.unwrap()["passed"],
            true,
            "the guard's verdict, kept to go on by"
        );
        // An agent kept before its guard's verdict was: none, and its input is checked as it goes on.
        let mut older = serde_json::to_value(&held).unwrap();
        older.as_object_mut().unwrap().remove("guard");
        assert!(serde_json::from_value::<Held>(older).unwrap().guard.is_none());
    }
}
