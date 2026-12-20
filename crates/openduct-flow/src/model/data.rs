// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading the data steps of [`crate::data`]: `jwt`, `markdown`, `compare`, `only_new`, `match`.

use std::time::Duration;

use serde_json::{Map, Value as Json};

use super::{Kind, Reader, duration, text};
use crate::data::jwt::{ALGORITHMS, Algorithm, JwtAction, MAX_LEEWAY};
use crate::data::markdown::RawHtml;
use crate::data::{CompareStep, DataStep, JwtStep, Keep, MarkdownStep, OnlyNewStep};

mod compare; // its rules and against: last_time
mod invoice; // the invoice_check step
mod matching; // the match step
mod price; // the price step

/// How many keys an only_new step remembers unless it says, and the most it may.
const REMEMBER: usize = 1_000;
const MOST_REMEMBERED: usize = 10_000;
/// The shortest and the longest an only_new step's `forget_after` may be: its times are kept to the minute, and ten
/// years is past any real wish to hear of an item again (a longer one is more likely a slip of the keyboard).
const LEAST_FORGET_AFTER: Duration = Duration::from_secs(60);
const MOST_FORGET_AFTER: Duration = Duration::from_secs(3_650 * 86_400);

/// The most fields a compare step names, to compare or to leave out.
const MAX_NAMED: usize = 200;

/// The longest a signed token is made to last.
const MOST_LIFE: Duration = Duration::from_secs(366 * 86_400);

fn only(s: &Map<String, Json>, at: &str, allowed: &[&str]) -> Result<(), String> {
    match s.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!(
            "{at}.{k}: not one of its settings ({})",
            allowed.join(", ")
        )),
        None => Ok(()),
    }
}

fn span(s: &Map<String, Json>, name: &str, at: &str, most: Duration) -> Result<Option<Duration>, String> {
    let Some(given) = s.get(name).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let d = text(Some(given))
        .and_then(duration)
        .ok_or_else(|| format!("{at}.{name}: a while, as 60s, 15m or 1h"))?;
    if d > most {
        return Err(format!("{at}.{name}: at most {}s", most.as_secs()));
    }
    Ok(Some(d))
}

impl Reader {
    pub(super) fn data_step(&self, kind: &str, name: &str, body: &Json, at: &str) -> Result<Kind, String> {
        let s = body
            .as_object()
            .ok_or_else(|| format!("{at}: a set of settings"))?;
        let step = match kind {
            "jwt" => DataStep::Jwt(Box::new(self.jwt(s, at)?)),
            "markdown" => DataStep::Markdown(self.markdown(s, at)?),
            "compare" => DataStep::Compare(Box::new(self.compare(s, name, at)?)),
            "only_new" => DataStep::OnlyNew(Box::new(self.only_new(s, name, at)?)),
            "match" => DataStep::Match(Box::new(self.matching(s, at)?)),
            "invoice_check" => DataStep::InvoiceCheck(Box::new(self.invoice_check(s, at)?)),
            "price" => DataStep::Price(Box::new(self.price_step(s, at)?)),
            "email_check" => {
                only(s, at, &["addresses", "mail_servers"])?;
                let addresses = s
                    .get("addresses")
                    .filter(|v| !v.is_null())
                    .ok_or_else(|| format!("{at}.addresses: an address, or a list of them"))?;
                let mail_servers = match s.get("mail_servers") {
                    None | Some(Json::Null) => true,
                    Some(Json::Bool(b)) => *b,
                    Some(_) => return Err(format!("{at}.mail_servers: true or false")),
                };
                DataStep::EmailCheck(Box::new(crate::data::email_check::EmailCheckStep {
                    addresses: self.tree(addresses, &format!("{at}.addresses"))?,
                    mail_servers,
                }))
            }
            other => return Err(format!("{at}: {other} is not a data step")),
        };
        Ok(Kind::Data(Box::new(step)))
    }

    fn only_new(&self, s: &Map<String, Json>, name: &str, at: &str) -> Result<OnlyNewStep, String> {
        let clear = match s.get("clear") {
            None | Some(Json::Bool(false)) => false,
            Some(Json::Bool(true)) => true,
            Some(_) => return Err(format!("{at}.clear: true, to forget the history")),
        };
        if clear {
            only(s, at, &["clear", "history"])?;
        } else {
            only(
                s,
                at,
                &["items", "key", "keep", "remember", "forget_after", "history"],
            )?;
        }
        let history = match text(s.get("history")) {
            None => name.to_owned(),
            Some(h) => {
                let h = h.trim();
                if h.is_empty()
                    || h.len() > 64
                    || !h
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    return Err(format!(
                        "{at}.history: a name of 1 to 64 letters, digits, '_' or '-'"
                    ));
                }
                h.to_owned()
            }
        };
        let keep = match text(s.get("keep")) {
            None | Some("new") => Keep::New,
            Some("higher") => Keep::Higher,
            Some("later") => Keep::Later,
            Some(other) => return Err(format!("{at}.keep: new, higher or later, not {other:?}")),
        };
        let remember = match s.get("remember") {
            None | Some(Json::Null) => REMEMBER,
            Some(v) => v
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| (1..=MOST_REMEMBERED).contains(n))
                .ok_or_else(|| format!("{at}.remember: how many keys are kept, 1 to {MOST_REMEMBERED}"))?,
        };
        let forget_after = match s.get("forget_after").filter(|v| !v.is_null()) {
            None => None,
            Some(v) => Some(
                text(Some(v))
                    .and_then(duration)
                    .filter(|d| (LEAST_FORGET_AFTER..=MOST_FORGET_AFTER).contains(d))
                    .ok_or_else(|| {
                        format!(
                            "{at}.forget_after: how long after it was last seen a key is forgotten, as 12h or 30d \
                             (1m to 3650d)"
                        )
                    })?,
            ),
        };
        let kept = if keep == Keep::Higher { "higher" } else { "later" };
        if keep != Keep::New && s.contains_key("remember") {
            return Err(format!(
                "{at}.remember: keep: {kept} remembers only the highest key"
            ));
        }
        // The highest key is what the next run compares with: forgotten, every item of the next list would pass.
        if keep != Keep::New && forget_after.is_some() {
            return Err(format!(
                "{at}.forget_after: keep: {kept} remembers only the highest key, and never forgets it"
            ));
        }
        let template = |n: &str| {
            s.get(n)
                .map(|v| self.template(v, &format!("{at}.{n}")))
                .transpose()
        };
        let items = template("items")?;
        if !clear && items.is_none() {
            return Err(format!("{at}.items: the list, as {{{{ steps.orders.rows }}}}"));
        }
        let key = template("key")?;
        if keep != Keep::New && key.is_none() {
            return Err(format!("{at}.key: what is compared, as {{{{ item.id }}}}"));
        }
        Ok(OnlyNewStep {
            items: items.unwrap_or_else(|| crate::template::Template::text("")),
            key,
            keep,
            remember,
            forget_after,
            history,
            clear,
        })
    }

    fn compare(&self, s: &Map<String, Json>, name: &str, at: &str) -> Result<CompareStep, String> {
        only(
            s,
            at,
            &[
                "a",
                "b",
                "on",
                "fields",
                "ignore",
                "loosely",
                "rules",
                "against",
                "keep",
                "gone_after",
                "failed",
                "report_first",
            ],
        )?;
        let last_time = self.last_time(s, name, at)?;
        let list = |name: &str| {
            s.get(name)
                .ok_or_else(|| format!("{at}.{name}: a list of records, as {{{{ steps.crm.rows }}}}"))
                .and_then(|v| self.template(v, &format!("{at}.{name}")))
        };
        let names = |name: &str| -> Result<Option<Vec<String>>, String> {
            let wrong = || format!("{at}.{name}: field names, as [plan, seats]");
            match s.get(name) {
                None | Some(Json::Null) => Ok(None),
                Some(Json::String(one)) if !one.trim().is_empty() => Ok(Some(vec![one.trim().to_owned()])),
                Some(Json::Array(all)) if all.len() <= MAX_NAMED => all
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::trim)
                            .filter(|n| !n.is_empty())
                            .map(str::to_owned)
                    })
                    .collect::<Option<Vec<_>>>()
                    .map(Some)
                    .ok_or_else(wrong),
                Some(Json::Array(_)) => Err(format!("{at}.{name}: at most {MAX_NAMED} fields")),
                Some(_) => Err(wrong()),
            }
        };
        let fields = names("fields")?;
        if fields.as_ref().is_some_and(Vec::is_empty) {
            return Err(format!(
                "{at}.fields: at least one field, or none named to compare them all"
            ));
        }
        let on = super::merge::fields_on(s.get("on"), at)?;
        // Against last time both lists are this one's: a field matches itself.
        if last_time.is_some() && on.iter().any(|(x, y)| x != y) {
            return Err(format!(
                "{at}.on: the fields that tell items apart, as site or [site, page]: against last time the list is \
                 compared with itself"
            ));
        }
        let ignore = names("ignore")?.unwrap_or_default();
        compare::ignored_problem(&ignore, at)?;
        Ok(CompareStep {
            a: list("a")?,
            b: if last_time.is_some() {
                None
            } else {
                Some(list("b")?)
            },
            on,
            fields,
            ignore,
            rules: compare::rules(s.get("rules"), at)?,
            last_time: last_time.map(Box::new),
            loosely: match s.get("loosely") {
                None => false,
                Some(Json::Bool(b)) => *b,
                Some(_) => return Err(format!("{at}.loosely: true or false")),
            },
        })
    }

    fn markdown(&self, s: &Map<String, Json>, at: &str) -> Result<MarkdownStep, String> {
        let to_html = match text(s.get("to")) {
            Some("html") => true,
            Some("markdown") => false,
            other => {
                return Err(format!(
                    "{at}.to: html (Markdown written as HTML) or markdown (HTML written as Markdown){}",
                    other.map(|o| format!(", not {o:?}")).unwrap_or_default()
                ));
            }
        };
        only(
            s,
            at,
            if to_html {
                &["to", "text", "raw_html"]
            } else {
                &["to", "text"]
            },
        )?;
        let given = s
            .get("text")
            .ok_or_else(|| format!("{at}.text: what to write, as {{{{ value.body }}}}"))?;
        let raw_html = match text(s.get("raw_html")) {
            None | Some("escape") => RawHtml::Escape,
            Some("keep") => RawHtml::Keep,
            Some(other) => return Err(format!("{at}.raw_html: escape or keep, not {other:?}")),
        };
        Ok(MarkdownStep {
            to_html,
            text: self.template(given, &format!("{at}.text"))?,
            raw_html,
        })
    }

    fn jwt(&self, s: &Map<String, Json>, at: &str) -> Result<JwtStep, String> {
        let action = match text(s.get("action")) {
            Some("sign") => JwtAction::Sign,
            Some("verify") => JwtAction::Verify,
            Some("decode") => JwtAction::Decode,
            other => {
                return Err(format!(
                    "{at}.action: sign, verify or decode{}",
                    other.map(|o| format!(", not {o:?}")).unwrap_or_default()
                ));
            }
        };
        let allowed: &[&str] = match action {
            JwtAction::Sign => &[
                "action",
                "credential",
                "algorithm",
                "claims",
                "header",
                "expires_in",
            ],
            JwtAction::Verify => &[
                "action",
                "credential",
                "algorithm",
                "token",
                "issuer",
                "audience",
                "leeway",
            ],
            JwtAction::Decode => &["action", "token"],
        };
        only(s, at, allowed)?;
        let algorithm = match text(s.get("algorithm")) {
            None => Algorithm::Hs256,
            Some(name) => {
                Algorithm::parse(name).ok_or_else(|| format!("{at}.algorithm: {ALGORITHMS}, not {name:?}"))?
            }
        };
        let credential = match action {
            JwtAction::Decode => None,
            _ => Some(
                text(s.get("credential"))
                    .filter(|c| !c.trim().is_empty())
                    .ok_or_else(|| {
                        format!("{at}.credential: the jwt credential holding the key, by its name")
                    })?
                    .to_owned(),
            ),
        };
        let template = |name: &str| {
            s.get(name)
                .map(|v| self.template(v, &format!("{at}.{name}")))
                .transpose()
        };
        let token = template("token")?;
        if action != JwtAction::Sign && token.is_none() {
            return Err(format!("{at}.token: the token, as {{{{ value.token }}}}"));
        }
        let record = |name: &str| -> Result<Option<super::Tree>, String> {
            match s.get(name) {
                None | Some(Json::Null) => Ok(None),
                Some(v @ (Json::Object(_) | Json::String(_))) => {
                    self.tree(v, &format!("{at}.{name}")).map(Some)
                }
                Some(_) => Err(format!("{at}.{name}: a record of fields")),
            }
        };
        let claims = record("claims")?;
        if action == JwtAction::Sign && claims.is_none() {
            return Err(format!(
                "{at}.claims: what the token says, as {{sub: \"{{{{ value.id }}}}\"}}"
            ));
        }
        Ok(JwtStep {
            action,
            credential,
            algorithm,
            claims,
            header: record("header")?,
            expires_in: span(s, "expires_in", at, MOST_LIFE)?,
            token,
            issuer: template("issuer")?,
            audience: template("audience")?,
            leeway: span(s, "leeway", at, MAX_LEEWAY)?.unwrap_or(Duration::from_secs(60)),
        })
    }
}
