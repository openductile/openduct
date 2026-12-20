// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reminders before a form or an approval expires (`remind:`), and waits counted in working hours (`hours:
//! business`). A question nobody answers on a Friday afternoon is not left to expire quietly: each reminder goes, at
//! its time, where the question went - a reply in its Slack thread, a reply to its Telegram message, an e-mail in the
//! same conversation - and with `to` somewhere else too, which is escalation. A reminder is dropped once the question
//! is answered.
//!
//! When the run reaches the step, each reminder is worked out once - its time (`after` may be a formula, so what is
//! urgent is reminded sooner), its words - and kept with the waiting run ([`Asked`]); the runs that wait send it at
//! its time, on one node, as they time a wait out ([`crate::waits`]).

use std::time::Duration;

use chrono_tz::Tz;
use openduct_expr::{Env, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use super::{Button, Message, Messenger, Via};
use crate::template::{Format, Template};
use crate::working_hours::Hours;

/// The most reminders a step sends.
pub(crate) const MOST: usize = 5;
/// The settings a reminder takes.
const SETTINGS: &[&str] = &["after", "to", "text"];
/// The settings a reminder's `to` takes: where it goes, not what it says.
const TO_SETTINGS: &[&str] = &["app", "credential", "to", "team", "subject"];

/// When a reminder goes: a while after the question, or a formula giving one (`'{{ If(urgent, "4h", "24h") }}'`).
#[derive(Debug, Clone)]
enum After {
    Fixed(Duration),
    Formula(Template),
}

#[derive(Debug, Clone)]
struct Remind {
    after: After,
    /// Somewhere else it goes too (escalation), as a `via` names it.
    to: Option<Via>,
    /// Its words: the title, how long it has waited and when it expires, unless it says.
    text: Option<Template>,
}

/// A step's reminders, and whether its waits count working hours.
#[derive(Debug, Clone, Default)]
pub struct Reminders {
    list: Vec<Remind>,
    /// `hours: business`: its reminders and its timeout count the workspace's working hours.
    pub business: bool,
}

/// Where a message went: its messenger's app, the credential it went with, and to whom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub app: String,
    pub credential: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub team: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
}

impl Place {
    /// Its messenger.
    pub(crate) fn messenger(&self) -> Option<Messenger> {
        Messenger::read(&self.app)
    }
}

/// A reminder as worked out when the run reached its step: when it goes, its words, and where else it goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub at: i64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Place>,
}

/// A question asked in a messenger, as its waiting run keeps it to follow it up: where it went and what it said, its
/// buttons, its reminders, and whether its message is changed once it is decided or expires. Kept with the run (its
/// record is sealed where the installation keeps no values); never an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// Where the question went (`via`): none when it was not sent, and only reminders with a `to` go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
    /// Its message changed once it is decided or expires (`via.update`, on unless it says false).
    #[serde(default)]
    pub update: bool,
    /// The time zone its times are shown in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub zone: String,
    /// Kind of what it asks: `approval` or `form`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<Reminder>,
    /// Whose message started the run, as `approvers` names them (`telegram:12345`): for `approvers: requester`, when
    /// the approval is answered in the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requester: Option<String>,
}

impl Asked {
    /// The time zone its times are shown in.
    pub(crate) fn zone(&self) -> Tz {
        self.zone.parse().unwrap_or(Tz::UTC)
    }
}

/// A while, as a person says it: `4h`, `1d 2h`, `30m`.
pub(crate) fn span(d: Duration) -> String {
    let secs = d.as_secs();
    let (days, hours, minutes) = (secs / 86_400, secs % 86_400 / 3_600, secs % 3_600 / 60);
    let mut parts = Vec::new();
    for (n, unit) in [(days, "d"), (hours, "h"), (minutes, "m")] {
        if n > 0 {
            parts.push(format!("{n}{unit}"));
        }
    }
    if parts.is_empty() {
        format!("{}s", secs.max(1))
    } else {
        parts.join(" ")
    }
}

fn after_of(v: &Json, at: &str, how: (&str, Format)) -> Result<After, String> {
    let wrong = || format!("{at}.after: how long after the question, as 4h or 1d, or a formula giving it");
    let Json::String(text) = v else {
        return Err(wrong());
    };
    if crate::template::is_worked_out(text) {
        return Template::read(text, how.0, how.1)
            .map(After::Formula)
            .map_err(|e| format!("{at}.after: {e}"));
    }
    crate::model::duration(text)
        .filter(|d| *d >= Duration::from_secs(1))
        .map(After::Fixed)
        .ok_or_else(wrong)
}

/// Reads a step's `remind` and `hours`, beside its `timeout`; `asked` says whether its question is sent (`via`), so a
/// reminder has where to go without a `to`.
pub(crate) fn read(
    remind: Option<&Json>,
    hours: Option<&Json>,
    timeout: Duration,
    asked: bool,
    at: &str,
    how: (&str, Format),
) -> Result<Option<Reminders>, String> {
    let business = match hours {
        None | Some(Json::Null) => false,
        Some(Json::String(h)) if h == "clock" => false,
        Some(Json::String(h)) if h == "business" => true,
        Some(_) => {
            return Err(format!(
                "{at}.hours: business (count the workspace's working hours) or clock"
            ));
        }
    };
    let given: &[Json] = match remind {
        None | Some(Json::Null) => &[],
        Some(Json::Array(list)) if !list.is_empty() && list.len() <= MOST => list,
        Some(Json::Array(list)) if list.len() > MOST => {
            return Err(format!("{at}.remind: at most {MOST} reminders"));
        }
        Some(_) => {
            return Err(format!(
                "{at}.remind: a list of reminders, each as {{after: 4h}} (and to, text)"
            ));
        }
    };
    let mut list = Vec::with_capacity(given.len());
    for (i, item) in given.iter().enumerate() {
        let place = format!("{at}.remind[{i}]");
        let s: &Map<String, Json> = item
            .as_object()
            .ok_or_else(|| format!("{place}: a reminder, as {{after: 4h}}"))?;
        if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{place}.{k}: not a setting of a reminder ({})",
                SETTINGS.join(", ")
            ));
        }
        let after = after_of(s.get("after").unwrap_or(&Json::Null), &place, how)?;
        if let After::Fixed(d) = &after
            && *d >= timeout
        {
            return Err(format!(
                "{place}.after: {} is not before the step's timeout ({}): it would never be sent",
                span(*d),
                span(timeout)
            ));
        }
        let to = match s.get("to") {
            None | Some(Json::Null) => None,
            Some(v) => {
                if let Some(k) = v
                    .as_object()
                    .and_then(|o| o.keys().find(|k| !TO_SETTINGS.contains(&k.as_str())))
                {
                    return Err(format!(
                        "{place}.to.{k}: where it goes ({}); its words are the reminder's text",
                        TO_SETTINGS.join(", ")
                    ));
                }
                Some(super::read(v, &format!("{place}.to"), how)?)
            }
        };
        if to.is_none() && !asked {
            return Err(format!(
                "{place}: a reminder goes where the question went - give the step a via - or to its own to"
            ));
        }
        let text = match s.get("text") {
            None | Some(Json::Null) => None,
            Some(Json::String(t)) if t.chars().count() <= super::MAX_TEXT => {
                Some(Template::read(t, how.0, how.1).map_err(|e| format!("{place}.text: {e}"))?)
            }
            Some(_) => {
                return Err(format!(
                    "{place}.text: text of at most {} characters",
                    super::MAX_TEXT
                ));
            }
        };
        list.push(Remind { after, to, text });
    }
    Ok((business || !list.is_empty()).then_some(Reminders { list, business }))
}

/// What a step's reminders are worked out from, when the run reaches it.
pub(crate) struct Plan<'a> {
    /// When it began to wait, and when it expires.
    pub since: i64,
    pub until: i64,
    /// The working hours, when they are counted.
    pub hours: Option<&'a Hours>,
    pub zone: Tz,
    pub title: &'a str,
}

impl Reminders {
    /// Each reminder's time and words, the soonest first: one that would come once the step has expired is dropped.
    pub(crate) fn plan(&self, plan: &Plan<'_>, env: &Env<'_>) -> Result<Vec<Reminder>, String> {
        let mut out = Vec::with_capacity(self.list.len());
        for (i, r) in self.list.iter().enumerate() {
            let at_place = format!("remind[{i}]");
            let after = match &r.after {
                After::Fixed(d) => *d,
                After::Formula(t) => {
                    let text = t.render(env).map_err(|e| format!("{at_place}.after: {e}"))?;
                    crate::model::duration(&text)
                        .filter(|d| *d >= Duration::from_secs(1))
                        .ok_or_else(|| format!("{at_place}.after: {text:?} is not a while, as 4h or 1d"))?
                }
            };
            let at = Hours::after(plan.hours, plan.since, after)?;
            if at >= plan.until {
                continue;
            }
            let expires = crate::working_hours::shown(plan.until, plan.zone);
            let mut names: Vec<(String, Value)> = env.names.to_vec();
            names.push(("waited".to_owned(), Value::text(span(after))));
            names.push(("expires".to_owned(), Value::text(expires.clone())));
            let with = Env {
                value: env.value,
                message: env.message,
                names: &names,
            };
            let text = match &r.text {
                Some(t) => t.render(&with).map_err(|e| format!("{at_place}.text: {e}"))?,
                None => format!(
                    "Still waiting: {} (asked {} ago; expires at {expires})",
                    plan.title,
                    span(after)
                ),
            };
            let to =
                r.to.as_ref()
                    .map(|v| place_of(v, &with))
                    .transpose()
                    .map_err(|e| format!("{at_place}.to: {e}"))?;
            out.push(Reminder {
                at,
                text: super::cut(&text, super::MAX_TEXT),
                to,
            });
        }
        out.sort_by_key(|r| r.at);
        Ok(out)
    }
}

/// Where a `via` sends, worked out for the run.
pub(crate) fn place_of(via: &Via, env: &Env<'_>) -> Result<Place, String> {
    let render = |t: &Option<Template>| -> Result<String, String> {
        t.as_ref()
            .map(|t| t.render(env))
            .transpose()
            .map(|t| t.unwrap_or_default().trim().to_owned())
    };
    let to = render(&via.to)?;
    if to.is_empty() && via.messenger.needs_to() {
        return Err("to: worked out to nothing: whom is it sent to?".to_owned());
    }
    Ok(Place {
        app: via.messenger.app().to_owned(),
        credential: via.credential.clone(),
        to,
        team: render(&via.team)?,
        subject: render(&via.subject)?,
    })
}

/// The question as its run keeps it to follow it up: `m` is the message sent (none when it was not).
pub(crate) fn asked(
    via: Option<&Via>,
    m: Option<&Message>,
    kind: &str,
    zone: Tz,
    reminders: Vec<Reminder>,
) -> Asked {
    Asked {
        place: via.zip(m).map(|(v, m)| Place {
            app: v.messenger.app().to_owned(),
            credential: v.credential.clone(),
            to: m.to.clone(),
            team: m.team.clone(),
            subject: m.subject.clone(),
        }),
        title: m.map(|m| m.title.clone()).unwrap_or_default(),
        body: m.map(|m| m.body.clone()).unwrap_or_default(),
        buttons: m.map(|m| m.buttons.clone()).unwrap_or_default(),
        update: via.is_some_and(|v| v.update),
        zone: zone.name().to_owned(),
        kind: kind.to_owned(),
        reminders,
        requester: None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use serde_json::json;

    use super::*;

    fn read_it(remind: Json, timeout: &str, asked: bool) -> Result<Option<Reminders>, String> {
        read(
            Some(&remind),
            None,
            crate::model::duration(timeout).unwrap(),
            asked,
            "steps.ok",
            (openduct_expr::DEFAULT, Format::Formulas),
        )
    }

    #[test]
    fn a_reminder_past_the_timeout_is_refused_when_the_workflow_is_read() {
        let refused = read_it(json!([{ "after": "48h" }]), "48h", true).unwrap_err();
        assert!(refused.contains("never be sent"), "{refused}");
        assert!(read_it(json!([{ "after": "40h" }]), "48h", true).is_ok());
        let many: Vec<Json> = (1..=6).map(|h| json!({ "after": format!("{h}h") })).collect();
        assert!(
            read_it(json!(many), "48h", true)
                .unwrap_err()
                .contains("at most 5")
        );
        assert!(
            read_it(json!([{ "after": "soon" }]), "48h", true)
                .unwrap_err()
                .contains("4h")
        );
        assert!(read_it(json!([{ "after": "4h", "colour": "red" }]), "48h", true).is_err());
        // Nowhere to go: no via, no to.
        assert!(
            read_it(json!([{ "after": "4h" }]), "48h", false)
                .unwrap_err()
                .contains("via")
        );
        let escalated =
            json!([{ "after": "4h", "to": { "app": "slack", "credential": "c", "to": "@lead" } }]);
        assert!(read_it(escalated, "48h", false).is_ok());
        let words_in_to =
            json!([{ "after": "4h", "to": { "app": "slack", "credential": "c", "text": "x" } }]);
        assert!(
            read_it(words_in_to, "48h", true)
                .unwrap_err()
                .contains("reminder's text")
        );
        let hours = |h: Json| {
            read(
                None,
                Some(&h),
                Duration::from_secs(60),
                true,
                "s",
                (openduct_expr::DEFAULT, Format::default()),
            )
        };
        assert!(hours(json!("business")).unwrap().unwrap().business);
        assert!(hours(json!("clock")).unwrap().is_none());
        assert!(hours(json!("nights")).is_err());
    }

    #[test]
    fn reminders_are_worked_out_the_soonest_first_a_formula_by_the_run_and_one_past_expiry_dropped() {
        let r = read_it(
            json!([
                { "after": "40h", "text": "Lead {{ value.name }} waiting {{ waited }}; expires {{ expires }}" },
                { "after": "{{ If(value.tag = \"pricing\", \"4h\", \"24h\") }}" },
                { "after": "{{ \"60h\" }}" },
            ]),
            "48h",
            true,
        )
        .unwrap()
        .unwrap();
        let names: Vec<(String, Value)> = Vec::new();
        let value = Value::from_json(&json!({ "name": "Ada", "tag": "pricing" }));
        let env = Env {
            value: &value,
            message: &Value::Null,
            names: &names,
        };
        let plan = Plan {
            since: 0,
            until: 48 * 3_600_000,
            hours: None,
            zone: Tz::UTC,
            title: "Reply to Ada?",
        };
        let planned = r.plan(&plan, &env).unwrap();
        assert_eq!(planned.len(), 2, "the one after expiry is dropped");
        assert_eq!(planned[0].at, 4 * 3_600_000);
        assert!(
            planned[0].text.contains("Reply to Ada?") && planned[0].text.contains("4h"),
            "{}",
            planned[0].text
        );
        assert_eq!(planned[1].at, 40 * 3_600_000);
        assert_eq!(
            planned[1].text,
            "Lead Ada waiting 1d 16h; expires 00:00 UTC on Sat 3 Jan"
        );
        // Counted in working hours: 4 working hours from Friday 15:00 come on Monday.
        let hours = Hours::read("Mon-Fri 09:00-17:00 UTC", "").unwrap();
        let friday = chrono::DateTime::parse_from_rfc3339("2026-12-18T15:00:00Z")
            .unwrap()
            .timestamp_millis();
        let plan = Plan {
            since: friday,
            until: friday + 30 * 86_400_000,
            hours: Some(&hours),
            zone: Tz::UTC,
            title: "T",
        };
        let first = &r.plan(&plan, &env).unwrap()[0];
        assert_eq!(
            first.at - friday,
            (2 + 64 + 2) * 3_600_000,
            "2h on Friday, the weekend, 2h on Monday"
        );
        assert_eq!(span(Duration::from_secs(90 * 60)), "1h 30m");
    }
}
