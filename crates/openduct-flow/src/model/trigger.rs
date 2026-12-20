// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What starts a workflow's runs, read: one `trigger:` - or several, each named, in `triggers:`. Each run starts
//! from the one trigger that fired; nothing waits for the others. A run says which one in `trigger.name`, beside its
//! kind (`trigger.trigger`), so a branch can give each one's fields one shape before the steps they share.
//!
//! ```yaml
//! triggers:
//!   - name: mail
//!     gmail: { when: new_email, credential: inbox }
//!   - name: form
//!     form: { title: Ask a question, fields: [{ name: question }] }
//! ```
//!
//! Combinations that cannot work are refused when the file is read, naming the trigger and what to do: two that
//! would start two runs for the same thing (the same topic, the same poll, the same schedule), more than one Run
//! button, chat or "failed runs sent here", and a topic's or another workflow's failures' trigger without
//! `may_wait: true` in a workflow whose runs wait.

use serde_json::{Map, Value as Json};

use super::{
    AppTrigger, HookStream, Idempotency, Step, TRIGGER_NAMES, TRIGGERS, app_trigger, hook_stream, lane, text,
    webhook,
};

/// What starts a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    /// A request to `/hooks/<workflow id>`; a token, when given, must come with it - or the caller signs in as the
    /// credential says (a `basic`, `bearer`, `header` or `jwt` one); from one of `allow_from`, when it lists any; its
    /// answer sent as a step writes it, when it says `stream`; a repeat answered as its first call, by `idempotency`.
    Webhook {
        token: Option<String>,
        credential: Option<String>,
        allow_from: Vec<crate::ip_range::IpRange>,
        stream: Option<HookStream>,
        idempotency: Option<Idempotency>,
    },
    /// A run at each interval, counted from midnight UTC (`every: 15m` runs at :00, :15, :30, :45) - or up to its
    /// spread after each.
    Every(crate::calendar::Interval),
    // cron-schedules
    /// A run at set times - a cron expression, or every day, weekday, week or month at a time, or every hour at a
    /// minute - in the schedule's time zone.
    Calendar(crate::calendar::Calendar),
    /// A run for every message of a topic. `may_wait`: its runs may stop to wait for an answer - and the messages
    /// after one that waits run without waiting for it.
    Topic {
        name: String,
        earliest: bool,
        may_wait: bool,
    },
    /// A run when someone asks for one: the studio's Run button, or `POST /api/workflows/<id>/run`.
    Manual,
    /// A run for each record another workflow sends to CatchErr: that record, with why its run failed. `may_wait`:
    /// its runs may stop to wait for an answer, as a topic's may.
    Failed { workflow: String, may_wait: bool },
    /// A run for each failed run another workflow sends here, naming this one in its `on_failure`.
    FailedRuns,
    /// A run for each message of a conversation, on the studio's chat page, a site's or a front end's: see
    /// [`crate::chat`].
    Chat(Box<crate::chat::Chat>),
    /// A run for each answer to a form the studio serves at `/forms/<hook>`: the answers, by field.
    Form(Box<crate::forms::Form>),
    /// A trigger of an app's: a poll for new items, or the app's own webhook deliveries.
    App(AppTrigger),
    /// A table's new or changed rows, polled by a cursor column.
    Rows(Box<crate::databases::trigger::RowsTrigger>),
    /// New files in a folder, polled, or a Redis channel's messages (see [`crate::storage::Watch`]).
    Storage(Box<crate::storage::Watch>),
    /// A feed's new items, polled (see [`crate::web::FeedTrigger`]).
    Feed(Box<crate::web::FeedTrigger>),
    /// New messages in a folder of any mailbox, over IMAP (see [`crate::mailbox::MailWatch`]).
    Mailbox(Box<crate::mailbox::MailWatch>),
    /// Events of devices on Device Connect, as they are sent (see [`crate::devices::trigger`]).
    Devices(Box<crate::devices::DeviceEvents>),
}

/// The most triggers one workflow has.
pub const MAX_TRIGGERS: usize = 10;
/// The longest name a trigger has.
const MAX_NAME: usize = 40;

/// One of what starts a workflow's runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// Its name among the workflow's `triggers:` - what `trigger.name` says in the runs it starts; none for the one
    /// `trigger:` a workflow has, whose runs say none.
    pub name: Option<String>,
    pub trigger: Trigger,
    /// How its events are lined up by who sent them: `key`, `gather`, `one_at_a_time` (model/lane.rs).
    pub lane: lane::Lane,
}

impl Named {
    /// Where in the workflow file it is, for what is said about it: `trigger`, or `triggers[1] (form)`.
    pub(crate) fn at(&self, index: usize) -> String {
        match &self.name {
            Some(name) => format!("triggers[{index}] ({name})"),
            None => "trigger".to_owned(),
        }
    }
}

impl Trigger {
    /// Its kind in one word, as a run's `trigger.trigger` says it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Webhook { .. } => "webhook",
            Self::Every(_) | Self::Calendar(_) => "schedule",
            Self::Topic { .. } => "topic",
            Self::Manual => "manual",
            Self::Failed { .. } | Self::FailedRuns => "failed",
            Self::Chat(_) => "chat",
            Self::Form(_) => "form",
            Self::App(_) => "app",
            Self::Rows(_) => "database",
            Self::Storage(w) => w.kind(),
            Self::Feed(_) => "feed",
            Self::Mailbox(_) => "mailbox",
            Self::Devices(_) => "device_connect",
        }
    }

    /// Whether its runs come from a topic of their own rather than the workflow's: a topic's, or another
    /// workflow's failures.
    pub fn reads_apart(&self) -> bool {
        matches!(self, Self::Topic { .. } | Self::Failed { .. })
    }
}

/// The triggers a workflow file names: its `trigger:` (none written: by hand), or each of its `triggers:`.
pub(super) fn read(top: &Map<String, Json>, id: &str) -> Result<Vec<Named>, String> {
    let Some(list) = top.get("triggers") else {
        let (trigger, lane) = lined(top.get("trigger")).map_err(|e| format!("trigger: {e}"))?;
        if matches!(&trigger, Trigger::Failed { workflow, .. } if *workflow == id) {
            return Err("trigger: failed.workflow: another workflow, not this one".to_owned());
        }
        return Ok(vec![Named {
            name: None,
            trigger,
            lane,
        }]);
    };
    if top.contains_key("trigger") {
        return Err(
            "triggers: a workflow has trigger or triggers, not both - with several, each is named in triggers"
                .to_owned(),
        );
    }
    let items = list.as_array().ok_or(
        "triggers: a list, each with a name and its kind: [{name: mail, gmail: {...}}, {name: form, form: {...}}]",
    )?;
    if items.is_empty() {
        return Err("triggers: at least one, or trigger: for one with no name".to_owned());
    }
    if items.len() > MAX_TRIGGERS {
        return Err(format!(
            "triggers: at most {MAX_TRIGGERS}: a workflow with more is better made several"
        ));
    }
    let mut out: Vec<Named> = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let named = entry(item, i)?;
        if out.iter().any(|t| t.name == named.name) {
            return Err(format!(
                "{}: another trigger has this name: give each its own",
                named.at(i)
            ));
        }
        if matches!(&named.trigger, Trigger::Failed { workflow, .. } if *workflow == id) {
            return Err(format!(
                "{}: failed.workflow: another workflow, not this one",
                named.at(i)
            ));
        }
        out.push(named);
    }
    together(&out)?;
    Ok(out)
}

/// One entry of `triggers:`: its name, its kind and that kind's settings, and what a test it starts runs on.
fn entry(item: &Json, i: usize) -> Result<Named, String> {
    let at = format!("triggers[{i}]");
    let fields = item.as_object().ok_or_else(|| {
        format!("{at}: a trigger with its name, as {{name: orders, webhook: {{token: ...}}}}")
    })?;
    let name = text(fields.get("name")).map(str::trim).ok_or_else(|| {
        format!("{at}.name: the trigger's name, as mail or web_form: what trigger.name says in its runs")
    })?;
    if !name_ok(name) {
        return Err(format!(
            "{at}.name: {name:?} is letters, digits, '_' and '-', starting with a letter, at most {MAX_NAME}"
        ));
    }
    let at = format!("{at} ({name})");
    let kinds: Map<String, Json> = fields
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "name" | "sample"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if kinds.len() != 1 {
        return Err(format!(
            "{at}: one kind of trigger beside its name (and a sample, what a test it starts runs on), as \
             webhook: {{...}} or schedule: {{...}}"
        ));
    }
    let (trigger, lane) = lined(Some(&Json::Object(kinds))).map_err(|e| format!("{at}: {e}"))?;
    Ok(Named {
        name: Some(name.to_owned()),
        trigger,
        lane,
    })
}

/// Whether `name` is a trigger's name: letters, digits, `_` and `-`, starting with a letter.
pub(crate) fn name_ok(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name.len() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// What several triggers cannot be together: two that would start two runs for one thing, and more than one of
/// what a workflow has once.
fn together(all: &[Named]) -> Result<(), String> {
    for (i, a) in all.iter().enumerate() {
        for (j, b) in all.iter().enumerate().skip(i + 1) {
            if let Some(why) = clash(&a.trigger, &b.trigger) {
                return Err(format!("{} and {} {why}", a.at(i), b.at(j)));
            }
        }
    }
    Ok(())
}

/// Why two triggers cannot be on one workflow; none when they can.
fn clash(a: &Trigger, b: &Trigger) -> Option<String> {
    Some(match (a, b) {
        (Trigger::Manual, Trigger::Manual) => {
            "are both by hand: the workflow's one Run button starts it, whatever its triggers - keep one".to_owned()
        }
        (Trigger::Chat(_), Trigger::Chat(_)) => {
            "are both chats: a workflow has one chat, at one address - keep one, or make a workflow for the other"
                .to_owned()
        }
        (Trigger::FailedRuns, Trigger::FailedRuns) => {
            "both take the failed runs other workflows send here: each would run every one - keep one".to_owned()
        }
        (Trigger::Failed { workflow: x, .. }, Trigger::Failed { workflow: y, .. }) if x == y => format!(
            "both read the failures of workflow {x}: each would run every one - keep one"
        ),
        (Trigger::Topic { name: x, .. }, Trigger::Topic { name: y, .. }) if x == y => format!(
            "both read the topic {x}: each message would start two runs - keep one"
        ),
        // Two webhooks, or two forms, set alike are still two addresses: a call reaches one of them.
        (Trigger::Webhook { .. }, Trigger::Webhook { .. }) | (Trigger::Form(_), Trigger::Form(_)) => return None,
        _ if a == b => "are the same trigger: each would start a run for the same thing - keep one".to_owned(),
        _ => {
            let (x, y) = (
                crate::runner::polling::watching(a),
                crate::runner::polling::watching(b),
            );
            if x.is_empty() || x != y {
                return None;
            }
            "look at the same thing with the same sign-in: each new item would start two runs - keep one".to_owned()
        }
    })
}

/// The checks a workflow's steps make of what starts it, for each of its triggers: a webhook's or a chat's answer
/// streamed from a step it has, and steps that wait only where their runs may.
pub(super) fn checked_with(triggers: &[Named], steps: &[Step]) -> Result<(), String> {
    for (i, named) in triggers.iter().enumerate() {
        let at = named.at(i);
        let said = |e: String| match e.strip_prefix("trigger: ") {
            Some(rest) if named.name.is_some() => format!("{at}: {rest}"),
            _ if named.name.is_some() => format!("{at}: {e}"),
            _ => e,
        };
        if let Trigger::Chat(chat) = &named.trigger {
            chat.check(steps).map_err(said)?;
        }
        hook_stream::check(&named.trigger, steps).map_err(said)?;
        lane::checked(&named.trigger, &named.lane, steps).map_err(said)?;
        crate::waits::check(&named.trigger, steps).map_err(said)?;
    }
    Ok(())
}

/// One trigger as written, and how its events are lined up: `key`, `gather` and `one_at_a_time` beside its own
/// settings (model/lane.rs).
fn lined(value: Option<&Json>) -> Result<(Trigger, lane::Lane), String> {
    let mut value = value.cloned();
    let (mut kind, mut lined) = (String::new(), Map::new());
    if let Some(Json::Object(fields)) = value.as_mut()
        && fields.len() == 1
        && let Some((k, Json::Object(settings))) = fields.iter_mut().next()
    {
        kind.clone_from(k);
        // Another kind's own `key` (a table's key column) is its own: only gather and one_at_a_time are refused there.
        let lines_up =
            k == "webhook" || (!TRIGGERS.contains(&k.as_str()) && crate::app_files::find(k).is_some());
        lined = lane::take(settings, lines_up);
    }
    let trigger = one(value.as_ref())?;
    let lane = lane::read(&kind, &lined, &trigger)?;
    Ok((trigger, lane))
}

/// One trigger as `trigger:` (or an entry of `triggers:`, its name aside) says it: none written, by hand.
pub(super) fn one(value: Option<&Json>) -> Result<Trigger, String> {
    let Some(value) = value else {
        return Ok(Trigger::Manual);
    };
    if let Some(name) = value.as_str().filter(|n| TRIGGER_NAMES.contains(n)) {
        return one(Some(&serde_json::json!({ name: {} })));
    }
    let fields = value
        .as_object()
        .ok_or("webhook, schedule, topic, manual or failed")?;
    let [(kind, settings)] = fields.iter().collect::<Vec<_>>()[..] else {
        return Err("one of webhook, schedule, topic, manual or failed".to_owned());
    };
    let settings = match settings {
        Json::Null => Map::new(),
        Json::Object(m) => m.clone(),
        _ => return Err(format!("{kind}: a set of settings")),
    };
    if !TRIGGERS.contains(&kind.as_str()) && crate::app_files::find(kind).is_none() {
        return Err(format!(
            "{kind:?} is not a trigger: webhook, schedule, topic, manual, form or failed"
        ));
    }
    let only = |allowed: &[&str]| -> Result<(), String> {
        match settings.keys().find(|k| !allowed.contains(&k.as_str())) {
            Some(k) => Err(format!(
                "{kind}.{k}: not a setting of {kind} ({})",
                allowed.join(", ")
            )),
            None => Ok(()),
        }
    };
    match kind.as_str() {
        "webhook" => webhook::read(&settings),
        // cron-schedules: an interval or set times (cron, or every: day with at, ...), either with a spread.
        "schedule" => crate::calendar::trigger(&settings),
        "topic" => {
            only(&["name", "start", "may_wait"])?;
            let name = text(settings.get("name"))
                .ok_or("topic.name: the topic to read")?
                .to_owned();
            let earliest = match text(settings.get("start")) {
                None | Some("latest") => false,
                Some("earliest") => true,
                Some(other) => return Err(format!("topic.start: earliest or latest, not {other:?}")),
            };
            Ok(Trigger::Topic {
                name,
                earliest,
                may_wait: may_wait(&settings, "topic")?,
            })
        }
        "manual" => {
            only(&[])?;
            Ok(Trigger::Manual)
        }
        // forms-and-resume
        "form" => Ok(Trigger::Form(Box::new(crate::forms::trigger(&settings, "form")?))),
        "failed" => {
            only(&["workflow", "may_wait"])?;
            let waits = may_wait(&settings, "failed")?;
            let workflow = match settings.get("workflow") {
                None | Some(Json::Null) => None,
                Some(Json::String(w)) if w.trim().is_empty() => None,
                Some(Json::String(w)) => Some(w.trim().to_owned()),
                Some(_) => {
                    return Err(
                        "failed.workflow: the id of the workflow whose failed runs start this one".to_owned(),
                    );
                }
            };
            match workflow {
                Some(workflow) => Ok(Trigger::Failed {
                    workflow,
                    may_wait: waits,
                }),
                None if waits => Err(
                    "failed.may_wait: for failed.workflow - a workflow that other workflows' \
                                      on_failure names may wait already, as one started by a webhook may"
                        .to_owned(),
                ),
                // Without a workflow: the failed runs every workflow naming this one in its `on_failure` sends.
                None => Ok(Trigger::FailedRuns),
            }
        }
        "chat" => Ok(Trigger::Chat(Box::new(crate::chat::Chat::parse(&settings)?))), // chat trigger
        "postgres" | "mysql" | "sqlserver" => crate::databases::trigger::read(kind, &settings), // sql databases
        "storage" | "redis" => crate::storage::watch::trigger(kind, &settings),                 // storage
        "device_connect" => crate::devices::trigger::read(&settings),                           // devices
        "feed" => crate::web::trigger::read(&settings),                                         // web
        "mailbox" => crate::mailbox::watch::trigger(&settings),                                 // messaging
        // app triggers: an app's own trigger, as `gmail: {when: new_email, credential: ...}`.
        app if crate::app_files::find(app).is_some() => {
            app_trigger::read(app, &settings).unwrap_or_else(|| Err(format!("{app:?} is not an app")))
        }
        other => Err(format!(
            "{other:?} is not a trigger: webhook, schedule, topic, manual, form or failed"
        )),
    }
}

/// A topic's or another workflow's failures' `may_wait`: whether its runs may stop to wait for an answer.
fn may_wait(settings: &Map<String, Json>, kind: &str) -> Result<bool, String> {
    match settings.get("may_wait") {
        None | Some(Json::Null) => Ok(false),
        Some(Json::Bool(b)) => Ok(*b),
        Some(_) => Err(format!(
            "{kind}.may_wait: true, to let its runs wait for an answer - a form, an approval, an agent's call a person \
             approves first. The messages after one that waits run without waiting for it"
        )),
    }
}

/// What a test run of a workflow is told started it: `trigger: test`, and - for one with several triggers - the
/// name of the one asked for, or of its first.
pub fn test_details(triggers: &[Named], asked: Option<&str>) -> Result<Json, String> {
    let mut details = serde_json::json!({ "trigger": "test" });
    let named = match asked {
        Some(asked) => Some(
            triggers
                .iter()
                .find(|t| t.name.as_deref() == Some(asked))
                .ok_or_else(|| {
                    let names: Vec<&str> = triggers.iter().filter_map(|t| t.name.as_deref()).collect();
                    match names.is_empty() {
                        true => {
                            format!("the workflow has one trigger, with no name: it has no trigger {asked:?}")
                        }
                        false => format!("no trigger is called {asked:?}: it has {}", names.join(", ")),
                    }
                })?,
        ),
        None => triggers.first(),
    };
    if let (Some(name), Some(fields)) = (named.and_then(|t| t.name.as_deref()), details.as_object_mut()) {
        fields.insert("name".to_owned(), Json::String(name.to_owned()));
    }
    Ok(details)
}

/// What a test of the trigger called `asked` (or the first) runs on, from the workflow's definition: that trigger's
/// own `sample`, or the workflow's.
pub fn sample_of<'a>(definition: &'a Json, asked: Option<&str>) -> Option<&'a Json> {
    let own = definition
        .get("triggers")
        .and_then(Json::as_array)
        .and_then(|all| match asked {
            Some(asked) => all.iter().find(|t| text(t.get("name")) == Some(asked)),
            None => all.first(),
        })
        .and_then(|t| t.get("sample"));
    own.or_else(|| definition.get("sample"))
}

#[cfg(test)]
#[path = "trigger_tests.rs"]
mod tests;
