// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Test customers: the fixed, made-up people a workspace tests with ("ZZ TEST", a number it owns, an address on its
//! own domain, the id the CRM gave them). In any workspace a run whose trigger event names one carries
//! `value.test_identity: true`, which the workflows downstream can check to leave it alone; a send to one is allowed
//! (they are yours), and in a workspace that does not hold sends, its step says it went to a test customer - what
//! the studio's daily check reads, with the runs that saw one, to find a test customer met where it should not be.

use std::collections::BTreeSet;

use openduct_expr::{Record, Value};

use super::recipients::{Kind, Recipient, email, phone};
use crate::run::{Effects, Event};

/// One test customer, as the workspace lists them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub phones: Vec<String>,
    pub emails: Vec<String>,
    /// The ids systems gave them (a CRM's contact id, a shop's customer number).
    pub ids: Vec<String>,
}

/// A workspace's test customers, kept as they are compared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identities {
    names: BTreeSet<String>,
    phones: BTreeSet<String>,
    emails: BTreeSet<String>,
    ids: BTreeSet<String>,
}

/// The most test customers a workspace lists.
pub const MOST: usize = 50;
/// The field a run's event gets when it names a test customer.
pub const FIELD: &str = "test_identity";

impl Identities {
    /// The test customers given, each checked: a name, and at least one phone number (with its country code),
    /// e-mail address or id.
    pub fn new(people: &[Identity]) -> Result<Self, String> {
        if people.len() > MOST {
            return Err(format!("at most {MOST} test customers"));
        }
        let mut out = Self::default();
        for p in people {
            let name = p.name.split_whitespace().collect::<Vec<_>>().join(" ");
            if name.is_empty() || name.chars().count() > 100 {
                return Err("a test customer's name: 1 to 100 characters".to_owned());
            }
            if p.phones.is_empty() && p.emails.is_empty() && p.ids.is_empty() {
                return Err(format!(
                    "{name}: a phone number, an e-mail address or an id that tells them apart"
                ));
            }
            out.names.insert(name.to_lowercase());
            for n in &p.phones {
                let t = n.trim();
                if !(t.starts_with('+') || t.starts_with("00")) {
                    return Err(format!(
                        "{name}: {n:?} is written with its country code (+1 555 0100)"
                    ));
                }
                out.phones
                    .insert(phone(t).ok_or_else(|| format!("{name}: {n:?} is not a phone number"))?);
            }
            for e in &p.emails {
                out.emails
                    .insert(email(e).ok_or_else(|| format!("{name}: {e:?} is not an e-mail address"))?);
            }
            for id in &p.ids {
                let id = id.trim();
                if id.len() < 3 || id.len() > 200 {
                    return Err(format!("{name}: an id of 3 to 200 characters"));
                }
                out.ids.insert(id.to_owned());
            }
        }
        Ok(out)
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Whether a recipient is a test customer.
    pub fn named(&self, r: &Recipient) -> bool {
        match r.kind {
            Kind::Phone => phone(&r.given).is_some_and(|p| self.phones.contains(&p)),
            Kind::Email | Kind::Attendees => email(&r.given).is_some_and(|e| self.emails.contains(&e)),
            Kind::Chat => self.ids.contains(r.given.trim()),
        }
    }

    /// Whether a text is one of theirs: a phone number, an address, an id or a name.
    fn is_theirs(&self, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() || text.len() > 300 {
            return false;
        }
        self.ids.contains(text)
            || self.names.contains(&text.to_lowercase())
            || email(text).is_some_and(|e| self.emails.contains(&e))
            || phone(text).is_some_and(|p| p.len() >= 7 && self.phones.contains(&p))
    }

    /// Whether `value` (an event's) names a test customer anywhere in it, a few levels down.
    pub fn in_value(&self, value: &Value) -> bool {
        let mut looked = 0;
        !self.is_empty() && self.found(value, 0, &mut looked)
    }

    fn found(&self, value: &Value, depth: usize, looked: &mut usize) -> bool {
        *looked += 1;
        if depth > 6 || *looked > 5_000 {
            return false;
        }
        match value {
            Value::Record(fields) => fields.values().any(|v| self.found(v, depth + 1, looked)),
            Value::List(items) => items.iter().any(|v| self.found(v, depth + 1, looked)),
            Value::Text(t) => self.is_theirs(t),
            Value::Number(_) | Value::BigNumber(_) => self.is_theirs(&crate::template::as_text(value)),
            _ => false,
        }
    }
}

/// Whether an event's value is marked as naming a test customer.
pub fn in_event(value: &Value) -> bool {
    matches!(value, Value::Record(r) if matches!(r.get(FIELD), Some(Value::Bool(true))))
}

/// `event` with `value.test_identity: true`, when its value is a record that names one of the workspace's test
/// customers; none when it names none, or is so marked already.
pub(crate) fn tagged(event: &Event, effects: &dyn Effects) -> Option<Event> {
    let guard = effects.send_guard()?;
    let Value::Record(fields) = &event.value else {
        return None;
    };
    if in_event(&event.value) || !guard.identities.in_value(&event.value) {
        return None;
    }
    let mut marked: Record = (**fields).clone();
    marked.insert(FIELD.to_owned(), Value::Bool(true));
    Some(Event {
        value: Value::record(marked),
        details: event.details.clone(),
    })
}
