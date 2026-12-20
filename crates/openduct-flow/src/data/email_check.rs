// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `email_check` step: e-mail addresses sorted into good, risky and bad before anything is sent to them - by
//! their form, by whether their domain takes mail at all (its MX records in DNS), and by three lists: role
//! addresses (`info@`), disposable providers and free mailboxes.
//!
//! It never connects to a mail server to ask whether a mailbox exists: that answer is unreliable (servers that
//! accept everything, greylisting), asking gets the asker's address blocked, and some providers forbid it. Only
//! the domain goes to DNS; nothing goes to a model.

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;
use std::time::Duration;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::model::Tree;
use crate::run::Effects;

/// The most addresses one step checks, and the domains looked up at once.
pub(crate) const MAX_ADDRESSES: usize = 10_000;
const AT_ONCE: usize = 16;
/// How long one lookup may take, and all of a step's together.
pub(crate) const LOOKUP_TIME: Duration = Duration::from_secs(2);
const ALL_TIME: Duration = Duration::from_secs(60);

/// An `email_check` step.
#[derive(Debug, Clone)]
pub struct EmailCheckStep {
    /// One address, or a list of them.
    pub addresses: Tree,
    /// Whether each domain's mail servers are looked up in DNS.
    pub mail_servers: bool,
}

/// The local parts that are a role, not a person: compared without dots, hyphens and underscores.
const ROLES: &[&str] = &[
    "info",
    "sales",
    "support",
    "admin",
    "administrator",
    "contact",
    "hello",
    "hi",
    "office",
    "noreply",
    "donotreply",
    "billing",
    "accounts",
    "accounting",
    "invoices",
    "finance",
    "jobs",
    "careers",
    "hr",
    "recruiting",
    "team",
    "marketing",
    "press",
    "media",
    "pr",
    "webmaster",
    "postmaster",
    "hostmaster",
    "abuse",
    "security",
    "privacy",
    "legal",
    "compliance",
    "help",
    "helpdesk",
    "service",
    "customerservice",
    "care",
    "enquiries",
    "inquiries",
    "mail",
    "email",
    "newsletter",
    "news",
    "orders",
    "order",
    "shop",
    "store",
    "bookings",
    "reservations",
    "reception",
    "it",
    "dev",
    "tech",
    "root",
    "all",
    "everyone",
    "staff",
    "kontakt",
    "contacto",
    "contato",
    "vertrieb",
    "buchhaltung",
    "ventas",
    "compras",
    "kundenservice",
    "bewerbung",
];

/// Free mailbox providers with one name, and those with a name in many countries (`yahoo.co.uk`, `gmx.at`).
const FREE: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "msn.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "web.de",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "mail.ru",
    "bk.ru",
    "inbox.ru",
    "list.ru",
    "aol.com",
    "zoho.com",
    "zohomail.com",
    "mail.com",
    "email.com",
    "fastmail.com",
    "hey.com",
    "tutanota.com",
    "tuta.io",
    "t-online.de",
    "freenet.de",
    "posteo.de",
    "mailbox.org",
    "orange.fr",
    "wanadoo.fr",
    "free.fr",
    "laposte.net",
    "sfr.fr",
    "libero.it",
    "virgilio.it",
    "tiscali.it",
    "alice.it",
    "seznam.cz",
    "wp.pl",
    "o2.pl",
    "onet.pl",
    "interia.pl",
    "rediffmail.com",
    "qq.com",
    "163.com",
    "126.com",
    "sina.com",
    "naver.com",
    "daum.net",
    "hanmail.net",
    "uol.com.br",
    "bol.com.br",
    "terra.com.br",
    "comcast.net",
    "verizon.net",
    "att.net",
    "sbcglobal.net",
    "btinternet.com",
    "sky.com",
    "ymail.com",
    "rocketmail.com",
    "bluewin.ch",
    "ziggo.nl",
    "telenet.be",
    "rambler.ru",
    "ukr.net",
    "abv.bg",
];
const FREE_ANYWHERE: &[&str] = &["hotmail", "live", "yahoo", "gmx", "yandex", "outlook"];

fn disposable() -> &'static HashSet<&'static str> {
    static LIST: OnceLock<HashSet<&'static str>> = OnceLock::new();
    LIST.get_or_init(|| {
        include_str!("disposable_domains.txt")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect()
    })
}

/// Whether the domain, or a domain it is under, is a disposable provider's.
pub(crate) fn is_disposable(domain: &str) -> bool {
    let mut rest = domain;
    loop {
        if disposable().contains(rest) {
            return true;
        }
        match rest.split_once('.') {
            Some((_, parent)) if parent.contains('.') => rest = parent,
            _ => return false,
        }
    }
}

pub(crate) fn is_free(domain: &str) -> bool {
    let labels: Vec<&str> = domain.split('.').collect();
    FREE.contains(&domain)
        || (labels.len() <= 3 && labels.first().is_some_and(|first| FREE_ANYWHERE.contains(first)))
}

/// Whether a local part names a role: its `+tag` left off, its dots, hyphens and underscores aside.
pub(crate) fn is_role(local: &str) -> bool {
    let plain: String = local
        .split('+')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !matches!(c, '.' | '-' | '_'))
        .flat_map(char::to_lowercase)
        .collect();
    ROLES.contains(&plain.as_str())
}

/// An address taken apart: what is wrong with its form, or its parts.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Form {
    pub(crate) local: String,
    /// The domain in lower case, as written.
    pub(crate) written: String,
    /// The domain as DNS takes it: an internationalized one in its ASCII form.
    pub(crate) domain: String,
    /// A form that is allowed and rare: a quoted local part.
    pub(crate) unusual: bool,
}

/// The form of an address, by the practical reading of RFC 5321 and 5322: one `@`, a local part of at most 64
/// bytes without spaces or doubled dots, a domain of at most 253 with labels of at most 63.
pub(crate) fn form_of(address: &str) -> Result<Form, String> {
    let address = address.trim();
    let (local, domain) = address.rsplit_once('@').ok_or("no @")?;
    if local.is_empty() {
        return Err("nothing before the @".to_owned());
    }
    if local.len() > 64 {
        return Err("more than 64 characters before the @".to_owned());
    }
    let quoted = local.len() >= 2 && local.starts_with('"') && local.ends_with('"');
    if !quoted {
        if local.contains('@') {
            return Err("more than one @".to_owned());
        }
        if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
            return Err("a dot at the start or end, or two dots together, before the @".to_owned());
        }
        if let Some(bad) = local
            .chars()
            .find(|c| !(c.is_alphanumeric() || "!#$%&'*+/=?^_`{|}~.-".contains(*c)))
        {
            return Err(if bad.is_whitespace() {
                "a space in it".to_owned()
            } else {
                format!("{bad:?} before the @")
            });
        }
    }
    let written = domain.to_lowercase();
    if written.is_empty() {
        return Err("nothing after the @".to_owned());
    }
    if written.starts_with('[') {
        return Err("an address in brackets after the @, not a domain".to_owned());
    }
    if written.chars().any(char::is_whitespace) {
        return Err("a space in it".to_owned());
    }
    // An internationalized domain is looked up in its ASCII form.
    let ascii = if written.is_ascii() {
        written.clone()
    } else {
        hickory_resolver::proto::rr::Name::from_utf8(&written)
            .map(|n| n.to_ascii().trim_end_matches('.').to_lowercase())
            .map_err(|_| "a domain that is not a name".to_owned())?
    };
    let labels: Vec<&str> = ascii.split('.').collect();
    if ascii.len() > 253 {
        return Err("a domain of more than 253 characters".to_owned());
    }
    if labels.len() < 2 {
        return Err("a domain with no dot in it".to_owned());
    }
    for label in &labels {
        let good = !label.is_empty()
            && label.len() <= 63
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-');
        if !good {
            return Err(if label.is_empty() {
                "a dot at the start or end of the domain, or two dots together".to_owned()
            } else {
                format!("{label:?} is not a part of a domain's name")
            });
        }
    }
    if labels
        .last()
        .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("a domain that ends in a number".to_owned());
    }
    Ok(Form {
        local: local.to_owned(),
        written,
        domain: ascii,
        unusual: quoted,
    })
}

/// What DNS says of a domain's mail: `Some(true)` it takes mail, `Some(false)` it does not, `None` DNS did not
/// say in time. And the hosts that take it, by preference.
fn accepts(answer: Option<&Result<Json, String>>) -> (Option<bool>, Vec<String>, Option<&'static str>) {
    let Some(Ok(found)) = answer else {
        return (None, Vec::new(), Some("dns_unsure"));
    };
    let flag = |name: &str| found.get(name) == Some(&Json::Bool(true));
    let mut hosts: Vec<(u64, String)> = found
        .get("mx")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some((
                m.get("preference").and_then(Json::as_u64).unwrap_or(0),
                m.get("host")?.as_str()?.trim_end_matches('.').to_lowercase(),
            ))
        })
        .collect();
    hosts.sort();
    // A single MX of "." says the domain takes no mail (RFC 7505).
    if hosts.len() == 1 && hosts.first().is_some_and(|(_, h)| h.is_empty()) {
        return (Some(false), Vec::new(), Some("no_mail_servers"));
    }
    let hosts: Vec<String> = hosts
        .into_iter()
        .map(|(_, h)| h)
        .filter(|h| !h.is_empty())
        .collect();
    if !hosts.is_empty() {
        return (Some(true), hosts, None);
    }
    if flag("nxdomain") {
        (Some(false), Vec::new(), Some("no_such_domain"))
    } else if flag("address") {
        // No MX and an address of its own: mail goes to the domain itself (RFC 5321, 5.1).
        (Some(true), Vec::new(), None)
    } else {
        (Some(false), Vec::new(), Some("no_mail_servers"))
    }
}

/// One address's result, from its form and what DNS said of its domain (`None`: not asked).
pub(crate) fn judged(address: &str, dns: Option<Option<&Result<Json, String>>>) -> Json {
    let form = match form_of(address) {
        Ok(form) => form,
        Err(reason) => {
            return json!({
                "address": address, "normalized": address.trim(), "form_ok": false, "reason": reason,
                "domain": null, "mail_servers": [], "accepts_mail": null, "role": false, "disposable": false,
                "free_mailbox": false, "verdict": "bad", "reasons": ["form"],
            });
        }
    };
    let (accepts_mail, hosts, dns_reason) = match dns {
        Some(answer) => accepts(answer),
        None => (None, Vec::new(), None),
    };
    let role = !form.unusual && is_role(&form.local);
    let disposable = is_disposable(&form.domain);
    let mut reasons: Vec<&str> = Vec::new();
    reasons.extend(dns_reason);
    if role {
        reasons.push("role");
    }
    if disposable {
        reasons.push("disposable");
    }
    if form.unusual {
        reasons.push("unusual_form");
    }
    let verdict = if accepts_mail == Some(false) {
        "bad"
    } else if reasons.is_empty() {
        "good"
    } else {
        "risky"
    };
    json!({
        "address": address,
        // Only the domain is the same in any case: the part before the @ is kept as written.
        "normalized": format!("{}@{}", form.local, form.written),
        "form_ok": true,
        "reason": if form.unusual { Json::from("a quoted part before the @: allowed, and rare") } else { Json::Null },
        "domain": form.domain,
        "mail_servers": hosts,
        "accepts_mail": accepts_mail,
        "role": role,
        "disposable": disposable,
        "free_mailbox": is_free(&form.domain),
        "verdict": verdict,
        "reasons": reasons,
    })
}

/// A domain's mail records, from the system's resolver: `{mx: [{host, preference}], address, nxdomain}`. An error
/// when DNS did not answer in time.
pub(crate) async fn look_up(domain: &str) -> Result<Value, String> {
    use hickory_resolver::proto::rr::{Name, RData};
    let unsure = |e: &dyn std::fmt::Display| format!("DNS did not say for {domain}: {e}");
    let resolver = hickory_resolver::TokioResolver::builder_tokio()
        .map_err(|e| unsure(&e))?
        .build()
        .map_err(|e| unsure(&e))?;
    // A dot at the end: the name as it is, never tried under this machine's own search domains.
    let name = Name::from_ascii(format!("{domain}.")).map_err(|e| unsure(&e))?;
    let mx = tokio::time::timeout(LOOKUP_TIME, resolver.mx_lookup(name.clone()))
        .await
        .map_err(|_| unsure(&"no answer in time"))?;
    match mx {
        Ok(found) => {
            let hosts: Vec<Json> = found
                .answers()
                .iter()
                .filter_map(|record| match &record.data {
                    RData::MX(mx) => {
                        Some(json!({ "host": mx.exchange.to_ascii(), "preference": mx.preference }))
                    }
                    _ => None,
                })
                .collect();
            Ok(Value::from_json(
                &json!({ "mx": hosts, "address": false, "nxdomain": false }),
            ))
        }
        Err(e) if e.is_nx_domain() => Ok(Value::from_json(
            &json!({ "mx": [], "address": false, "nxdomain": true }),
        )),
        Err(e) if e.is_no_records_found() => {
            let address = match tokio::time::timeout(LOOKUP_TIME, resolver.lookup_ip(name)).await {
                Err(_) => return Err(unsure(&"no answer in time")),
                Ok(Ok(found)) => found.iter().next().is_some(),
                Ok(Err(e)) if e.is_nx_domain() || e.is_no_records_found() => false,
                Ok(Err(e)) => return Err(unsure(&e)),
            };
            Ok(Value::from_json(
                &json!({ "mx": [], "address": address, "nxdomain": false }),
            ))
        }
        Err(e) => Err(unsure(&e)),
    }
}

/// Checks `addresses` (a text or a list): each domain looked up once, a few at a time, within the step's time.
pub(crate) async fn check(
    effects: &dyn Effects,
    addresses: &Value,
    mail_servers: bool,
) -> Result<Value, String> {
    let one = !matches!(addresses, Value::List(_));
    let given: Vec<String> = match addresses {
        Value::Null => Vec::new(),
        Value::List(all) => all
            .iter()
            .filter(|v| !matches!(v, Value::Null))
            .map(crate::template::as_text)
            .collect(),
        other => vec![crate::template::as_text(other)],
    };
    if given.len() > MAX_ADDRESSES {
        return Err(format!(
            "addresses: {} of them: at most {MAX_ADDRESSES} in one step",
            given.len()
        ));
    }
    let mut dns: BTreeMap<String, Result<Json, String>> = BTreeMap::new();
    if mail_servers {
        let domains: Vec<String> = given
            .iter()
            .filter_map(|a| form_of(a).ok().map(|f| f.domain))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let jobs = domains
            .iter()
            .map(|d| {
                let job: std::pin::Pin<Box<dyn Future<Output = Result<Json, String>> + Send + '_>> =
                    Box::pin(async move {
                        let found = effects.mail_servers(d).await?;
                        serde_json::from_str(&found.to_json()).map_err(|e| e.to_string())
                    });
                job
            })
            .collect();
        // Past the step's time, the domains still waiting are not known: unsure, not bad.
        if let Ok(answers) = tokio::time::timeout(ALL_TIME, crate::ai_steps::at_most(jobs, AT_ONCE)).await {
            dns.extend(domains.iter().cloned().zip(answers));
        }
    }
    let results: Vec<Json> = given
        .iter()
        .map(|a| {
            let answer = mail_servers.then(|| form_of(a).ok().and_then(|f| dns.get(&f.domain)));
            judged(a, answer)
        })
        .collect();
    let count = |verdict: &str| results.iter().filter(|r| r["verdict"] == verdict).count();
    let mut out = json!({
        "good": count("good"), "risky": count("risky"), "bad": count("bad"),
        "domains_looked_up": dns.len(),
    });
    if let Some(fields) = out.as_object_mut() {
        if one {
            // One address in: its own result, with the list of one beside it.
            if let Some(Json::Object(first)) = results.first() {
                fields.extend(first.clone());
            }
        }
        fields.insert("results".to_owned(), Json::Array(results));
    }
    Ok(Value::from_json(&out))
}

#[cfg(test)]
#[path = "email_check_tests.rs"]
mod tests;
