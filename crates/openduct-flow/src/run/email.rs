// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `email` step - through the credential's mail server, or a provider's API with `via` - and an app's step whose
//! action sends e-mail: suppressed addresses left out, a `once` key taken in the send ledger before anything goes and
//! settled after ([`crate::sending`]).

use std::sync::Arc;

use openduct_expr::{Env, Record, Value};
use serde_json::{Map, Value as Json, json};

use super::{Done, EmailRequest, Run};
use crate::model::{Defined, Email, Step, Tree};
use crate::sending::ledger::{self, Found, Outcome, Taker};
use crate::sending::meters::{Counted, count};
use crate::sending::{MAY_HAVE_BEEN_SENT, OnSuppressed, Reason, Sends, Settings, events, via};

/// A key taken for a send, to settle once it is known what came of it.
struct Taken {
    sends: Arc<dyn Sends>,
    taker: Taker,
}

/// What a step's key comes to before it sends.
enum Once {
    /// No key (or nowhere to keep one): it sends.
    Free,
    /// Its key is its own: it sends, and settles the key after.
    Taken(Taken),
    /// Sent before: what to answer.
    Sent(Value),
}

/// Who a provider is, for a person told to look at its log.
fn whose_log(provider: Option<via::Provider>) -> String {
    match provider.and_then(|p| crate::app_files::find(p.app())) {
        Some(app) => format!("{}'s log", app.name),
        None => "the mail server's log".to_owned(),
    }
}

impl Run<'_> {
    /// Who holds a key, as the ledger knows: this step, here in this run - the run's first part's id, so a Run again
    /// of it is the same holder - as a digest.
    fn sender(&self, step: &str) -> String {
        let run = self
            .segment
            .key_base
            .clone()
            .unwrap_or_else(|| self.trace.root.clone());
        crate::sending::digest(
            "sender",
            &format!("{}\n{run}\n{}\n{step}", self.workflow, self.place),
        )
    }

    /// Takes the step's `once` key, if it has one.
    async fn once_key(
        &self,
        step: &Step,
        s: &Settings,
        provider: &str,
        (to, whose): (&[String], &str),
        env: &Env<'_>,
    ) -> Result<Once, String> {
        let (Some(once), Some(sends)) = (&s.once, self.effects.sends()) else {
            return Ok(Once::Free);
        };
        let once = once.render(env).map_err(|e| format!("once: {e}"))?;
        if once.trim().is_empty() {
            return Err("once: the key came out empty".to_owned());
        }
        if once.len() > crate::sending::MAX_ONCE {
            return Err(format!("once: at most {} characters", crate::sending::MAX_ONCE));
        }
        let taker = Taker {
            key: crate::sending::digest(&sends.salt(), &format!("once:{once}")),
            me: self.sender(&step.name),
            run: self.segment.key_base.clone().unwrap_or_default(),
            step: step.name.clone(),
            provider: provider.to_owned(),
            keep_for: s.once_for,
        };
        match ledger::take(sends.as_ref(), &taker).await? {
            Found::Taken => Ok(Once::Taken(Taken { sends, taker })),
            Found::Sent(e) => {
                count(Counted::AlreadySent);
                Ok(Once::Sent(Value::from_json(&json!({
                    "sent": false,
                    "already_sent": true,
                    "to": to,
                    "provider": e.provider,
                    "message_id": e.message_id,
                    "sent_at": crate::runner::iso(e.at),
                    "run": e.run,
                    "step": e.step,
                }))))
            }
            Found::Uncertain(e) | Found::Busy(e) => {
                count(Counted::Uncertain);
                // Not tried again by the step: a person decides, and the Run again they confirm sends it.
                crate::delivery::note(crate::delivery::Sent {
                    delivery: crate::delivery::Delivery::MayHaveArrived(None),
                    repeatable: false,
                });
                Err(format!(
                    "the e-mail under this once key {MAY_HAVE_BEEN_SENT}: step {} of run {} handed it over at {} \
                     and it was never confirmed. Check {whose} for {} at that time; running this again from \
                     CatchErr sends it anyway",
                    e.step,
                    if e.run.is_empty() { "-" } else { &e.run },
                    crate::runner::iso(e.at),
                    to.join(", "),
                ))
            }
        }
    }

    /// Settles a key taken, by what came of the send.
    async fn settle(
        &self,
        taken: &Taken,
        sent: &Result<Done, String>,
        message_id: Option<String>,
        to: &[String],
        keyed_for: Option<std::time::Duration>,
    ) {
        let outcome = match sent {
            // The send guard held it: nothing went out, so the key is free for the run that may send it.
            Ok(Done::Value(answer) | Done::Noted(answer, _)) if crate::send_guard::is_held(answer) => {
                Outcome::NotSent
            }
            Ok(_) => {
                let salt = taken.sends.salt();
                Outcome::Sent {
                    message_id,
                    to: to
                        .iter()
                        .map(|a| crate::sending::address_digest(&salt, a))
                        .collect(),
                }
            }
            Err(_) if crate::delivery::seen().is_some_and(|s| s.delivery.may_have_arrived()) => {
                Outcome::Uncertain { keyed_for }
            }
            Err(_) => Outcome::NotSent,
        };
        let t = &taken.taker;
        if let Err(e) = ledger::settle(taken.sends.as_ref(), &t.key, &t.me, t.keep_for, outcome).await {
            tracing::warn!(
                step = t.step,
                error = e,
                "a send's key was not settled in the ledger"
            );
        }
    }

    /// Leaves suppressed addresses out of `lists`; answers them, each with why. With `on_suppressed: fail`, any
    /// fails the step.
    async fn left_out(&self, lists: &mut [&mut Vec<String>], on: OnSuppressed) -> Result<Vec<Json>, String> {
        let Some(sends) = self.effects.sends() else {
            return Ok(Vec::new());
        };
        let all: Vec<String> = lists.iter().flat_map(|l| l.iter().cloned()).collect();
        let listed: Vec<(String, Reason)> = events::listed_of(sends.as_ref(), &all).await?;
        if listed.is_empty() {
            return Ok(Vec::new());
        }
        if on == OnSuppressed::Fail {
            let why: Vec<String> = listed
                .iter()
                .map(|(a, r)| format!("{a} ({})", r.word()))
                .collect();
            return Err(format!(
                "on the suppression list, so nothing was sent (on_suppressed: fail): {}",
                why.join(", ")
            ));
        }
        let out = |a: &String| {
            let a = crate::sending::address_of(a);
            listed.iter().any(|(l, _)| crate::sending::address_of(l) == a)
        };
        for list in lists.iter_mut() {
            list.retain(|a| !out(a));
        }
        count(Counted::Suppressed(
            u64::try_from(listed.len()).unwrap_or(u64::MAX),
        ));
        Ok(listed
            .into_iter()
            .map(|(to, reason)| json!({ "to": to, "reason": reason.word() }))
            .collect())
    }

    /// An `email` step.
    pub(super) async fn email_step(&self, step: &Step, mail: &Email, env: &Env<'_>) -> Result<Done, String> {
        let s = &mail.sending;
        let credential = self.effects.credential(&mail.credential)?;
        let app = match s.via {
            None => {
                if !matches!(credential.kind.as_str(), "smtp" | "test") {
                    return Err(format!(
                        "{} is a {} credential: an email step takes an smtp one, or says via which provider",
                        mail.credential, credential.kind
                    ));
                }
                None
            }
            Some(p) => {
                let app = crate::app_files::find(p.app())
                    .ok_or_else(|| format!("via {}: its app is not in this installation", p.name()))?;
                if credential.kind != "test" && app.sign_in(&credential.kind).is_none() {
                    return Err(format!(
                        "{} is a {} credential: via {} takes a {} one",
                        mail.credential,
                        credential.kind,
                        p.name(),
                        app.name
                    ));
                }
                Some(app)
            }
        };
        let mut m = self.message(mail, env).await?;
        let suppressed = self
            .left_out(&mut [&mut m.to, &mut m.cc, &mut m.bcc], s.on_suppressed)
            .await?;
        if m.to.is_empty() {
            return Ok(Done::Value(Value::from_json(&json!({
                "sent": false, "to": [], "suppressed": suppressed,
            }))));
        }
        let provider = s.via.map_or("smtp", via::Provider::name);
        let recipients: Vec<String> = m.to.iter().chain(&m.cc).chain(&m.bcc).cloned().collect();
        let whose = whose_log(s.via);
        let taken = match self.once_key(step, s, provider, (&m.to, &whose), env).await? {
            Once::Sent(answer) => return Ok(Done::Value(answer)),
            Once::Taken(taken) => Some(taken),
            Once::Free => None,
        };
        // The key a provider is sent: the once key's own, so any run sending it carries the same.
        let key = match &taken {
            Some(t) => Some(format!("od-{}", t.taker.key)),
            None => self.key_for(&step.name),
        };
        let started = crate::runner::iso(crate::runner::now_ms());
        let (sent, message_id) = match (s.via, app) {
            (Some(p), Some(app)) => self.through(p, app, &mail.credential, &m, key.clone(), env).await,
            _ => {
                let request = EmailRequest {
                    credential,
                    to: m.to.clone(),
                    cc: m.cc.clone(),
                    bcc: m.bcc.clone(),
                    reply_to: m.reply_to.clone(),
                    subject: m.subject.clone(),
                    text: m.text.clone(),
                    html: m.html.clone(),
                    attachments: m.attachments.clone(),
                    message_id: smtp_id(taken.as_ref(), m.from.as_deref()),
                    in_reply_to: None,
                };
                // the send guard: held, or said
                match super::samples::email(self.effects, request).await {
                    Ok(done) => {
                        let id = match &done {
                            Done::Value(answer) | Done::Noted(answer, _) => {
                                answer_field(answer, "message_id")
                            }
                            _ => None,
                        };
                        (Ok(done), id)
                    }
                    Err(e) => (Err(e), None),
                }
            }
        };
        let keyed_for = s.via.and_then(via::Provider::keeps_key).filter(|_| key.is_some());
        if let Some(taken) = &taken {
            self.settle(taken, &sent, message_id, &recipients, keyed_for)
                .await;
        }
        finished(sent, &suppressed, (&whose, &m.to, &started))
    }

    /// Sends `m` through provider `p`'s app, by its action, signed with the credential `credential`; answers the
    /// step's result and the message's id.
    async fn through(
        &self,
        p: via::Provider,
        app: &'static crate::app_files::AppDef,
        credential: &str,
        m: &via::Message,
        key: Option<String>,
        env: &Env<'_>,
    ) -> (Result<Done, String>, Option<String>) {
        let mut inputs = match p.inputs(m) {
            Ok(inputs) => inputs,
            Err(e) => return (Err(format!("via {}: {e}", p.name())), None),
        };
        let action = p.action(m.template.is_some());
        // An action that takes its key as an input of its own (Resend's) is given the step's.
        if let Some(key) = &key
            && app
                .action(Some(action))
                .is_some_and(|(_, a)| a.inputs.iter().any(|i| i.name == "idempotency_key"))
        {
            inputs.insert("idempotency_key".to_owned(), json!(key));
        }
        let d = Defined {
            app,
            action: action.to_owned(),
            credential: credential.to_owned(),
            inputs: inputs.into_iter().map(|(k, v)| (k, Tree::Literal(v))).collect(),
            sending: None,
        };
        let wrap = |answer: Value| -> (Value, Option<String>) {
            let json: Json = serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null);
            let id = p.message_id(&json);
            let shown = json!({
                "sent": true, "to": m.to, "provider": p.name(), "message_id": id, "result": json,
            });
            (Value::from_json(&shown), id)
        };
        match super::samples::app(self, &d, env, key).await {
            Ok(Done::Value(answer)) => {
                let (shown, id) = wrap(answer);
                (Ok(Done::Value(shown)), id)
            }
            Ok(Done::Noted(answer, said)) => {
                let (shown, id) = wrap(answer);
                (Ok(Done::Noted(shown, said)), id)
            }
            Ok(other) => (Ok(other), None),
            Err(e) => (Err(e), None),
        }
    }

    /// The message an `email` step works out, before it is sent.
    async fn message(&self, mail: &Email, env: &Env<'_>) -> Result<via::Message, String> {
        let render = |t: &crate::Template, name: &str| t.render(env).map_err(|e| format!("{name}: {e}"));
        let list = |t: Option<&crate::Template>, name: &str| -> Result<Vec<String>, String> {
            Ok(match t {
                None => Vec::new(),
                Some(t) => render(t, name)?
                    .split([',', ';'])
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                    .map(str::to_owned)
                    .collect(),
            })
        };
        let optional = |t: Option<&crate::Template>, name: &str| -> Result<Option<String>, String> {
            t.map(|t| render(t, name)).transpose()
        };
        let as_json = |t: Option<&Tree>, name: &str| -> Result<Option<Json>, String> {
            t.map(|t| {
                let v = super::tree(t, env).map_err(|e| format!("{name}: {e}"))?;
                Ok(serde_json::from_str(&v.to_json()).unwrap_or(Json::Null))
            })
            .transpose()
        };
        let s = &mail.sending;
        let tags = match as_json(s.tags.as_ref(), "tags")? {
            None | Some(Json::Null) => Map::new(),
            Some(Json::Object(tags)) => tags,
            Some(_) => return Err("tags: a record of names and values".to_owned()),
        };
        Ok(via::Message {
            from: optional(s.from.as_ref(), "from")?.filter(|f| !f.trim().is_empty()),
            to: list(Some(&mail.to), "to")?,
            cc: list(mail.cc.as_ref(), "cc")?,
            bcc: list(mail.bcc.as_ref(), "bcc")?,
            reply_to: optional(mail.reply_to.as_ref(), "reply_to")?.filter(|r| !r.trim().is_empty()),
            // One line: a line break in it (a form's, say) is a space, and the message goes.
            subject: crate::app_files::one_line::joined(&render(&mail.subject, "subject")?),
            text: optional(mail.text.as_ref(), "text")?,
            html: optional(mail.html.as_ref(), "html")?,
            // files
            attachments: crate::files::steps::attachments(self.effects, &self.files, &mail.attachments, env)
                .await?,
            template: optional(s.template.as_ref(), "template")?.filter(|t| !t.trim().is_empty()),
            values: as_json(s.values.as_ref(), "values")?,
            stream: optional(s.stream.as_ref(), "stream")?.filter(|t| !t.trim().is_empty()),
            tags,
        })
    }

    /// A step of an app's action that sends e-mail: its recipients' suppressed addresses left out, its `once` key
    /// taken and settled.
    pub(super) async fn app_send(
        &self,
        step: &Step,
        d: &Defined,
        s: &Settings,
        env: &Env<'_>,
    ) -> Result<Done, String> {
        let Some((_, action)) = d.app.action(Some(&d.action)) else {
            return Err(format!("{} has no action {}", d.app.name, d.action));
        };
        let given = super::defined::inputs(d, env)?;
        let Value::Record(given) = given else {
            return Err("its inputs are not a record".to_owned());
        };
        // Each recipient input's addresses, as a list.
        let mut lists: Vec<(String, bool, Vec<String>)> = Vec::new();
        for input in action
            .inputs
            .iter()
            .filter(|i| i.recipient == Some(crate::send_guard::Kind::Email))
        {
            let (is_list, addresses) = match given.get(&input.name) {
                Some(Value::List(items)) => (true, items.iter().map(crate::template::as_text).collect()),
                Some(Value::Null) | None => continue,
                Some(one) => (
                    false,
                    crate::template::as_text(one)
                        .split([',', ';'])
                        .map(str::trim)
                        .filter(|a| !a.is_empty())
                        .map(str::to_owned)
                        .collect(),
                ),
            };
            lists.push((input.name.clone(), is_list, addresses));
        }
        let suppressed = {
            let mut refs: Vec<&mut Vec<String>> = lists.iter_mut().map(|(_, _, l)| l).collect();
            self.left_out(&mut refs, s.on_suppressed).await?
        };
        let recipients: Vec<String> = lists.iter().flat_map(|(_, _, l)| l.iter().cloned()).collect();
        if recipients.is_empty() {
            return Ok(Done::Value(Value::from_json(
                &json!({ "sent": false, "suppressed": suppressed }),
            )));
        }
        let mut inputs: Record = given.as_ref().clone();
        for (name, is_list, addresses) in &lists {
            let kept = if *is_list {
                Value::list(addresses.iter().map(|a| Value::from_json(&json!(a))).collect())
            } else {
                Value::from_json(&json!(addresses.join(", ")))
            };
            inputs.insert(name.clone(), kept);
        }
        let whose = format!("{}'s log", d.app.name);
        let taken = match self
            .once_key(step, s, &d.app.id, (&recipients, &whose), env)
            .await?
        {
            Once::Sent(answer) => return Ok(Done::Value(answer)),
            Once::Taken(taken) => Some(taken),
            Once::Free => None,
        };
        let key = match &taken {
            Some(t) => Some(format!("od-{}", t.taker.key)),
            None => self.key_for(&step.name),
        };
        let started = crate::runner::iso(crate::runner::now_ms());
        let sending = Defined {
            inputs: as_trees(&inputs),
            sending: None,
            ..d.clone()
        };
        let sent = super::samples::app(self, &sending, env, key.clone()).await;
        let message_id = match &sent {
            Ok(Done::Value(answer) | Done::Noted(answer, _)) => {
                ["MessageID", "MessageId", "messageId", "message_id", "id"]
                    .iter()
                    .find_map(|f| answer_field(answer, f))
            }
            _ => None,
        };
        let keyed_for = d
            .app
            .idempotency
            .as_ref()
            .filter(|k| k.covers(&d.action) && key.is_some())
            .map(|_| std::time::Duration::from_secs(23 * 3600));
        if let Some(taken) = &taken {
            self.settle(taken, &sent, message_id, &recipients, keyed_for)
                .await;
        }
        finished(sent, &suppressed, (&whose, &recipients, &started))
    }
}

/// A record's values as a step's inputs.
fn as_trees(inputs: &Record) -> Vec<(String, Tree)> {
    inputs
        .iter()
        .map(|(k, v)| {
            let json: Json = serde_json::from_str(&v.to_json()).unwrap_or(Json::Null);
            (k.clone(), Tree::Literal(json))
        })
        .collect()
}

/// The `Message-ID` a mail server is given for a message sent under a key: the key's own, so a message sent again
/// (a person said send it anyway) carries the same id, and a mailbox that has it already may put the two together.
fn smtp_id(taken: Option<&Taken>, from: Option<&str>) -> Option<String> {
    let t = taken?;
    let domain = from
        .and_then(|f| {
            crate::sending::address_of(f)
                .split_once('@')
                .map(|(_, d)| d.to_owned())
        })
        .unwrap_or_else(|| "openduct.invalid".to_owned());
    Some(format!("od-{}@{domain}", t.taker.key))
}

/// A field of an answer, as text.
fn answer_field(answer: &Value, name: &str) -> Option<String> {
    match answer {
        Value::Record(r) => r
            .get(name)
            .map(crate::template::as_text)
            .filter(|t| !t.is_empty() && t != "null"),
        _ => None,
    }
}

/// The step's result once it sent: the answer with the addresses left out beside it; or its error, with where to
/// look when the message may have gone.
fn finished(
    sent: Result<Done, String>,
    suppressed: &[Json],
    (whose, to, at): (&str, &[String], &str),
) -> Result<Done, String> {
    let with = |answer: Value| match answer {
        Value::Record(mut r) if !suppressed.is_empty() => {
            Arc::make_mut(&mut r).insert("suppressed".to_owned(), Value::from_json(&json!(suppressed)));
            Value::Record(r)
        }
        other => other,
    };
    match sent {
        Ok(Done::Value(answer)) => {
            count(Counted::Sent);
            Ok(Done::Value(with(answer)))
        }
        Ok(Done::Noted(answer, said)) => Ok(Done::Noted(with(answer), said)),
        Ok(other) => Ok(other),
        Err(e) if crate::delivery::seen().is_some_and(crate::delivery::Sent::unsettled_write) => {
            count(Counted::Uncertain);
            Err(format!("{e} - check {whose} for {} at {at}", to.join(", ")))
        }
        Err(e) => Err(e),
    }
}
