// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Delivery events, and the `suppression` step that keeps the list from them.
//!
//! Every provider's delivery-event trigger gives a run one shape: `{event, to, message_id, provider, reason, at}`,
//! `event` one of [`EVENTS`]. A `suppression` step given such an event lists a hard bounce, a complaint or an
//! unsubscribe; counts a soft bounce, listing the address after `soft_bounces` in a row (3 unless it says); and
//! clears the count when a message is delivered. It also adds an address by hand, takes one away, or says whether
//! one is listed:
//!
//! ```yaml
//! - suppression: { event: '{{ value }}' }
//! - suppression: { add: '{{ value.email }}', reason: complaint }
//! - suppression: { remove: '{{ value.email }}' }
//! - suppression: { check: '{{ value.email }}' }
//! ```

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json, json};

use super::{Reason, Sends, Suppressed, Write, address_digest, address_of};
use crate::model::Tree;
use crate::template::Template;

/// The words a delivery event's `event` is one of.
pub const EVENTS: &[&str] = &[
    "sent",
    "delivered",
    "delayed",
    "bounced",
    "soft_bounced",
    "complained",
    "unsubscribed",
    "opened",
    "clicked",
];

/// Soft bounces in a row that list an address unless the step says.
pub const SOFT_BOUNCES: u32 = 3;

/// What a `suppression` step does.
#[derive(Debug, Clone)]
pub enum SuppressionStep {
    /// Keeps the list from a delivery event.
    Event { event: Tree, soft_bounces: u32 },
    /// Lists an address, for a reason.
    Add { address: Template, reason: Reason },
    /// Takes an address off the list.
    Remove { address: Template },
    /// Says whether an address is listed.
    Check { address: Template },
}

/// Reads a `suppression` step at `at`.
pub(crate) fn read<T, R>(body: &Json, at: &str, template: T, tree: R) -> Result<SuppressionStep, String>
where
    T: Fn(&Json, &str) -> Result<Template, String>,
    R: Fn(&Json, &str) -> Result<Tree, String>,
{
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: event (a delivery event), add, remove or check (an address)"))?;
    let what: Vec<&str> = ["event", "add", "remove", "check"]
        .into_iter()
        .filter(|k| s.contains_key(*k))
        .collect();
    let [one] = what.as_slice() else {
        return Err(format!(
            "{at}: one of event (a delivery event), add, remove or check (an address)"
        ));
    };
    let known: &[&str] = match *one {
        "event" => &["event", "soft_bounces"],
        "add" => &["add", "reason"],
        _ => &[one],
    };
    if let Some(k) = s.keys().find(|k| !known.contains(&k.as_str())) {
        return Err(format!("{at}.{k}: not a setting of {one} ({})", known.join(", ")));
    }
    let field = |name: &str| s.get(name).unwrap_or(&Json::Null);
    Ok(match *one {
        "event" => SuppressionStep::Event {
            event: tree(field("event"), &format!("{at}.event"))?,
            soft_bounces: match s.get("soft_bounces") {
                None => SOFT_BOUNCES,
                Some(n) => n
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| (1..=50).contains(n))
                    .ok_or_else(|| format!("{at}.soft_bounces: from 1 to 50 in a row"))?,
            },
        },
        "add" => SuppressionStep::Add {
            address: template(field("add"), &format!("{at}.add"))?,
            reason: match s.get("reason").and_then(Json::as_str) {
                None => Reason::Manual,
                Some(word) => Reason::of_word(word).ok_or_else(|| {
                    format!(
                        "{at}.reason: hard_bounce, complaint, unsubscribe, soft_bounces or manual, not {word:?}"
                    )
                })?,
            },
        },
        "remove" => SuppressionStep::Remove {
            address: template(field("remove"), &format!("{at}.remove"))?,
        },
        _ => SuppressionStep::Check {
            address: template(field("check"), &format!("{at}.check"))?,
        },
    })
}

impl SuppressionStep {
    /// Runs the step: what it found or changed.
    pub(crate) async fn run(
        &self,
        effects: &dyn crate::run::Effects,
        env: &Env<'_>,
    ) -> Result<Value, String> {
        let Some(sends) = effects.sends() else {
            // A test run and a preview change no list: they say what they would do.
            return Ok(Value::from_json(
                &json!({ "test": "not changed", "suppression": self.shown(env)? }),
            ));
        };
        let sends = sends.as_ref();
        let answer = match self {
            Self::Event { event, soft_bounces } => {
                let event = crate::run::tree(event, env)?;
                let event: Json = serde_json::from_str(&event.to_json()).unwrap_or(Json::Null);
                from_event(sends, &event, *soft_bounces).await?
            }
            Self::Add { address, reason } => {
                let address = one_address(address, env, "add")?;
                let listed = add(sends, &address, *reason, "workflow").await?;
                json!({ "address": address, "listed": true, "reason": listed.reason.map(Reason::word) })
            }
            Self::Remove { address } => {
                let address = one_address(address, env, "remove")?;
                remove(sends, &address).await?;
                json!({ "address": address, "listed": false })
            }
            Self::Check { address } => {
                let address = one_address(address, env, "check")?;
                let digest = address_digest(&sends.salt(), &address);
                let found = sends.listed(std::slice::from_ref(&digest)).await?;
                let found = found.into_iter().find(Suppressed::blocks);
                json!({
                    "address": address,
                    "listed": found.is_some(),
                    "reason": found.as_ref().and_then(|f| f.reason).map(Reason::word),
                    "at": found.as_ref().map(|f| crate::runner::iso(f.at)),
                })
            }
        };
        Ok(Value::from_json(&answer))
    }

    fn shown(&self, env: &Env<'_>) -> Result<Json, String> {
        Ok(match self {
            Self::Event { event, .. } => {
                json!({ "event": serde_json::from_str::<Json>(&crate::run::tree(event, env)?.to_json()).ok() })
            }
            Self::Add { address, reason } => json!({ "add": address.render(env)?, "reason": reason.word() }),
            Self::Remove { address } => json!({ "remove": address.render(env)? }),
            Self::Check { address } => json!({ "check": address.render(env)? }),
        })
    }
}

fn one_address(address: &Template, env: &Env<'_>, what: &str) -> Result<String, String> {
    let written = address.render(env).map_err(|e| format!("{what}: {e}"))?;
    let address = address_of(&written);
    if !address.contains('@') {
        return Err(format!("{what}: {written:?} is not an e-mail address"));
    }
    Ok(address)
}

/// The address as the list may keep it: as written where values are kept, else none.
fn kept(address: &str) -> Option<String> {
    crate::keep_values::keeps().then(|| address.to_owned())
}

/// Lists `address` for `reason`, from `source`; answers its record.
pub async fn add(
    sends: &dyn Sends,
    address: &str,
    reason: Reason,
    source: &str,
) -> Result<Suppressed, String> {
    let digest = address_digest(&sends.salt(), address);
    let now = crate::runner::now_ms();
    let (address, source) = (address_of(address), source.to_owned());
    let listed = sends
        .list(
            &digest.clone(),
            Box::new(move |found| {
                // An address listed already keeps its first reason; only a soft count turns into one.
                if found.is_some_and(Suppressed::blocks) {
                    return Write::Leave;
                }
                Write::Put(Suppressed {
                    digest,
                    address: kept(&address),
                    reason: Some(reason),
                    source,
                    at: now,
                    soft: found.map_or(0, |f| f.soft),
                })
            }),
        )
        .await?;
    listed.ok_or_else(|| "the suppression list did not keep it".to_owned())
}

/// Takes `address` off the list, and clears its soft bounces.
pub async fn remove(sends: &dyn Sends, address: &str) -> Result<(), String> {
    let digest = address_digest(&sends.salt(), address);
    sends.list(&digest, Box::new(|_| Write::Remove)).await.map(|_| ())
}

/// The addresses an event is of: its `to`, text or a list.
fn addresses(event: &Json) -> Vec<String> {
    match event.get("to") {
        Some(Json::String(t)) => t
            .split([',', ';'])
            .map(address_of)
            .filter(|a| a.contains('@'))
            .collect(),
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(Json::as_str)
            .map(address_of)
            .filter(|a| a.contains('@'))
            .collect(),
        _ => Vec::new(),
    }
}

/// Keeps the list from a delivery event; answers what came of it for each address.
pub async fn from_event(sends: &dyn Sends, event: &Json, soft_bounces: u32) -> Result<Json, String> {
    let kind = event
        .get("event")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    if !EVENTS.contains(&kind.as_str()) {
        return Err(format!(
            "event: a delivery event's event is one of {}, not {kind:?}",
            EVENTS.join(", ")
        ));
    }
    let to = addresses(event);
    if to.is_empty() {
        return Err("event: the delivery event has no address in to".to_owned());
    }
    let source = event
        .get("provider")
        .and_then(Json::as_str)
        .filter(|p| !p.is_empty())
        .unwrap_or("events")
        .to_owned();
    let now = crate::runner::now_ms();
    let mut each = Vec::with_capacity(to.len());
    for address in to {
        let digest = address_digest(&sends.salt(), &address);
        let reason = match kind.as_str() {
            "bounced" => Some(Reason::HardBounce),
            "complained" => Some(Reason::Complaint),
            "unsubscribed" => Some(Reason::Unsubscribe),
            _ => None,
        };
        let (kind, source, written) = (kind.clone(), source.clone(), address.clone());
        let after = sends
            .list(
                &digest.clone(),
                Box::new(move |found| {
                    let listed = found.is_some_and(Suppressed::blocks);
                    match (kind.as_str(), reason) {
                        (_, Some(reason)) if !listed => Write::Put(Suppressed {
                            digest,
                            address: kept(&written),
                            reason: Some(reason),
                            source,
                            at: now,
                            soft: found.map_or(0, |f| f.soft),
                        }),
                        ("soft_bounced", _) if !listed => {
                            let soft = found.map_or(0, |f| f.soft).saturating_add(1);
                            Write::Put(Suppressed {
                                digest,
                                address: kept(&written),
                                reason: (soft >= soft_bounces).then_some(Reason::SoftBounces),
                                source,
                                at: now,
                                soft,
                            })
                        }
                        // Delivered: the soft bounces before were passing.
                        ("delivered", _) if found.is_some() && !listed => Write::Remove,
                        _ => Write::Leave,
                    }
                }),
            )
            .await?;
        let mut one = Map::new();
        one.insert("address".to_owned(), json!(address));
        one.insert(
            "listed".to_owned(),
            json!(after.as_ref().is_some_and(Suppressed::blocks)),
        );
        one.insert(
            "reason".to_owned(),
            json!(after.as_ref().and_then(|a| a.reason).map(Reason::word)),
        );
        one.insert(
            "soft_bounces".to_owned(),
            json!(after.as_ref().map_or(0, |a| a.soft)),
        );
        each.push(Json::Object(one));
    }
    Ok(json!({ "event": kind, "addresses": each }))
}

/// Of `addresses`, those listed, each with why; `salt` the store's.
pub(crate) async fn listed_of(
    sends: &dyn Sends,
    addresses: &[String],
) -> Result<Vec<(String, Reason)>, String> {
    if addresses.is_empty() {
        return Ok(Vec::new());
    }
    let salt = sends.salt();
    let digests: Vec<String> = addresses.iter().map(|a| address_digest(&salt, a)).collect();
    let found = sends.listed(&digests).await?;
    Ok(addresses
        .iter()
        .zip(&digests)
        .filter_map(|(address, digest)| {
            found
                .iter()
                .find(|f| f.digest == *digest)
                .and_then(|f| f.reason)
                .map(|r| (address.clone(), r))
        })
        .collect())
}
