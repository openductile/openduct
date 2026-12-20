// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Whether a sending domain is set up for mail to arrive: its SPF record (which servers may send for it), a DKIM key
//! (the signature mailbox providers check), and its DMARC policy (what a receiver does with mail that fails both) -
//! looked up in DNS, and each said in plain words with what to do about it. Read only: nothing is changed.

use std::time::Duration;

use serde_json::{Value as Json, json};

/// How long each lookup may take.
const LOOKUP: Duration = Duration::from_secs(5);

/// The DKIM selectors providers name their keys by, tried when none is given: Resend's, SendGrid's, Mailgun's,
/// Brevo's, Mailjet's, Postmark's, Google's and Microsoft's, and the common ones.
const SELECTORS: &[&str] = &[
    "resend",
    "s1",
    "s2",
    "k1",
    "mx",
    "smtp",
    "krs",
    "brevo1",
    "brevo2",
    "mail",
    "mailjet",
    "pm",
    "google",
    "selector1",
    "selector2",
    "default",
    "dkim",
];

/// What DNS gave: the TXT records at the domain, at `_dmarc.`, and at each selector tried that has one.
#[derive(Debug, Default, Clone)]
pub struct Found {
    pub spf: Vec<String>,
    pub dmarc: Vec<String>,
    pub dkim: Vec<(String, Vec<String>)>,
}

/// Whether `name` may be a domain asked about: letters, digits, `-` and `.`, at most 253, with a dot in it.
#[must_use]
pub fn is_domain(name: &str) -> bool {
    let name = name.trim().trim_end_matches('.');
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

/// Looks the domain up and says what it found: `{domain, ok, checks: [{name, ok, said, records}]}`.
///
/// # Errors
/// When `domain` is not a domain's name, or a resolver cannot be made.
pub async fn check(domain: &str, selector: Option<&str>) -> Result<Json, String> {
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if !is_domain(&domain) {
        return Err(format!(
            "{domain:?} is not a domain's name, such as mail.example.com"
        ));
    }
    let selectors: Vec<String> = match selector.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if is_domain(&format!("{s}.x")) => vec![s.to_owned()],
        Some(s) => return Err(format!("{s:?} is not a DKIM selector")),
        None => SELECTORS.iter().map(|s| (*s).to_owned()).collect(),
    };
    let resolver = hickory_resolver::TokioResolver::builder_tokio()
        .map_err(|e| format!("cannot look up {domain} in DNS: {e}"))?
        .build()
        .map_err(|e| format!("cannot look up {domain} in DNS: {e}"))?;
    let txt = |name: String| {
        let resolver = &resolver;
        async move {
            let Ok(name) = hickory_resolver::proto::rr::Name::from_str_relaxed(&name) else {
                return Vec::new();
            };
            let Ok(Ok(found)) = tokio::time::timeout(LOOKUP, resolver.txt_lookup(name)).await else {
                return Vec::new();
            };
            found
                .answers()
                .iter()
                .filter_map(|r| match &r.data {
                    hickory_resolver::proto::rr::RData::TXT(t) => Some(
                        t.txt_data
                            .iter()
                            .map(|part| String::from_utf8_lossy(part).into_owned())
                            .collect::<String>(),
                    ),
                    _ => None,
                })
                .take(20)
                .collect::<Vec<String>>()
        }
    };
    let mut found = Found {
        spf: txt(domain.clone()).await,
        dmarc: txt(format!("_dmarc.{domain}")).await,
        dkim: Vec::new(),
    };
    for s in selectors {
        let records = txt(format!("{s}._domainkey.{domain}")).await;
        if records.iter().any(|r| is_dkim(r)) {
            found.dkim.push((s, records));
        }
    }
    Ok(judge(&domain, &found, selector.is_some()))
}

fn is_dkim(record: &str) -> bool {
    let r = record.to_ascii_lowercase();
    r.contains("p=") && (r.starts_with("v=dkim1") || r.contains("k=rsa") || r.contains("k=ed25519"))
}

/// What the records found say, in plain words.
#[must_use]
pub fn judge(domain: &str, found: &Found, selector_given: bool) -> Json {
    let spf: Vec<&String> = found
        .spf
        .iter()
        .filter(|r| r.trim().to_ascii_lowercase().starts_with("v=spf1"))
        .collect();
    let (spf_ok, spf_said) = match spf.as_slice() {
        [] => (
            false,
            format!(
                "No SPF record: receiving servers cannot tell which servers may send for {domain}. Add the TXT \
                 record your provider gives you (v=spf1 include:... ~all)."
            ),
        ),
        [one] if one.trim_end().ends_with("+all") => (
            false,
            "The SPF record lets any server send for it (+all): change its end to ~all or -all.".to_owned(),
        ),
        [one] if !one.contains("all") && !one.contains("redirect=") => (
            false,
            "The SPF record does not say what to do with other servers: end it with ~all or -all.".to_owned(),
        ),
        [_] => (
            true,
            "SPF is there: receiving servers can tell which servers may send for it.".to_owned(),
        ),
        _ => (
            false,
            "More than one SPF record: receivers count that as an error. Put them together in one."
                .to_owned(),
        ),
    };
    let (dkim_ok, dkim_said) = match found.dkim.as_slice() {
        [] if selector_given => (
            false,
            "No DKIM key under that selector: check the name your provider showed you, and that its record is \
             published."
                .to_owned(),
        ),
        [] => (
            false,
            "No DKIM key found under the usual names. Publish the records your provider gives you - or, if you \
             did, give the selector it named (the part before ._domainkey)."
                .to_owned(),
        ),
        keys => (
            true,
            format!(
                "DKIM is there ({}): mail it signs can be checked as yours.",
                keys.iter().map(|(s, _)| format!("{s}._domainkey")).collect::<Vec<_>>().join(", ")
            ),
        ),
    };
    let dmarc: Vec<&String> = found
        .dmarc
        .iter()
        .filter(|r| r.trim().to_ascii_lowercase().starts_with("v=dmarc1"))
        .collect();
    let policy = dmarc.first().and_then(|r| {
        r.split(';')
            .filter_map(|p| p.trim().split_once('='))
            .find(|(k, _)| k.trim().eq_ignore_ascii_case("p"))
            .map(|(_, v)| v.trim().to_ascii_lowercase())
    });
    let (dmarc_ok, dmarc_said) = match (dmarc.len(), policy.as_deref()) {
        (0, _) => (
            false,
            format!(
                "No DMARC record: the large mailbox providers ask senders of much mail for one. Add a TXT record at \
                 _dmarc.{domain}, such as v=DMARC1; p=none; rua=mailto:you@{domain}, and tighten it later."
            ),
        ),
        (1, Some("quarantine" | "reject")) => (
            true,
            "DMARC is there, and mail that fails SPF and DKIM is kept out.".to_owned(),
        ),
        (1, Some("none")) => (
            true,
            "DMARC is there, and only watches (p=none): once your reports show your mail passes, change it to \
             quarantine."
                .to_owned(),
        ),
        (1, _) => (false, "The DMARC record has no policy (p=): add p=none to start.".to_owned()),
        _ => (
            false,
            "More than one DMARC record: receivers ignore them all. Keep one.".to_owned(),
        ),
    };
    let checks = vec![
        json!({ "name": "SPF", "ok": spf_ok, "said": spf_said, "records": spf }),
        json!({ "name": "DKIM", "ok": dkim_ok, "said": dkim_said,
                "records": found.dkim.iter().map(|(s, _)| format!("{s}._domainkey.{domain}")).collect::<Vec<_>>() }),
        json!({ "name": "DMARC", "ok": dmarc_ok, "said": dmarc_said, "records": dmarc }),
    ];
    json!({ "domain": domain, "ok": spf_ok && dkim_ok && dmarc_ok, "checks": checks })
}
