// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a guard finds in a text, without a model: personal data (e-mail addresses, phone numbers, payment card
//! numbers that pass the Luhn check, IBANs that pass their mod-97 check, IP addresses, national id numbers that pass
//! their own checks) and secrets by their shapes (the prefixes services give their keys, private key blocks, JSON web
//! tokens, bearer and basic credentials, passwords in links and beside their names); links and their hosts. Every
//! finding is a place in the text and a kind, never its value: what is found is not copied into a record. The same
//! findings are what is masked in a request to a model ([`crate::masking`]).

use std::sync::OnceLock;

use regex::Regex;

use super::checks;

/// A kind of thing a guard finds and may mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sensitive {
    Email,
    Phone,
    Card,
    Iban,
    Ip,
    NationalId,
    Secret,
}

impl Sensitive {
    pub const ALL: [Self; 7] = [
        Self::Email,
        Self::Phone,
        Self::Card,
        Self::Iban,
        Self::Ip,
        Self::NationalId,
        Self::Secret,
    ];
    /// Personal data: every kind but secrets.
    pub const PERSONAL: [Self; 6] = [
        Self::Email,
        Self::Phone,
        Self::Card,
        Self::Iban,
        Self::Ip,
        Self::NationalId,
    ];

    /// The kind's name, as a workflow says it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Card => "card",
            Self::Iban => "iban",
            Self::Ip => "ip",
            Self::NationalId => "national_id",
            Self::Secret => "secret",
        }
    }

    /// The kind as a masked text says it: `[email]`, `[national id]`.
    pub fn label(self) -> &'static str {
        match self {
            Self::NationalId => "national id",
            other => other.name(),
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// One shape a kind is found by: a pattern - its first group, when it has one, is what is found (a bearer token, not
/// the word before it) - and what a match must also pass.
struct Rule {
    kind: Sensitive,
    pattern: &'static str,
    holds: fn(&str) -> bool,
}

/// The prefixes services give their keys and tokens, and JSON web tokens.
const KEYS: &str = concat!(
    r"\b(?:sk|pk|rk)_(?:live|test)_[0-9A-Za-z]{16,}",
    r"|\bwhsec_[A-Za-z0-9+/=]{20,}",
    r"|\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{20,}",
    r"|\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
    r"|\bgh[pousr]_[A-Za-z0-9]{36,}",
    r"|\bgithub_pat_[A-Za-z0-9_]{40,}",
    r"|\bglpat-[A-Za-z0-9_-]{20,}",
    r"|\bxox[abprs]-[A-Za-z0-9-]{10,}",
    r"|\bAIza[0-9A-Za-z_-]{35}",
    r"|\bSG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}",
    r"|\bnpm_[A-Za-z0-9]{36}",
    r"|\bhf_[A-Za-z0-9]{30,}",
    r"|\bshp(?:at|ss|ca|pa)_[a-fA-F0-9]{32}",
    r"|\bsq0(?:atp|csp)-[A-Za-z0-9_-]{22,}",
    r"|\bgsk_[A-Za-z0-9]{40,}",
    r"|\bxai-[A-Za-z0-9]{40,}",
    r"|\bpypi-[A-Za-z0-9_-]{50,}",
    r"|\bdop_v1_[a-f0-9]{64}",
    r"|\bATATT[A-Za-z0-9_=-]{20,}",
    r"|\bntn_[A-Za-z0-9]{40,}",
    r"|\blin_api_[A-Za-z0-9]{40}",
    r"|\bkey-[0-9a-f]{32}\b",
    r"|\b\d{8,10}:AA[A-Za-z0-9_-]{33}\b",
    r"|\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
);

/// Every rule, the most particular kinds first, so a key's digits or an IBAN's are not taken for a phone number:
/// where two findings would overlap, the earlier rule's is kept.
const RULES: &[Rule] = &[
    Rule {
        kind: Sensitive::Secret,
        pattern: r"-----BEGIN [A-Z ]{0,20}PRIVATE KEY-----[\s\S]{0,8000}?-----END [A-Z ]{0,20}PRIVATE KEY-----",
        holds: checks::any,
    },
    Rule {
        kind: Sensitive::Secret,
        pattern: KEYS,
        holds: checks::any,
    },
    Rule {
        kind: Sensitive::Secret,
        pattern: r"(?i)\bbearer\s+([A-Za-z0-9._~+/-]{16,}=*)",
        holds: checks::token,
    },
    Rule {
        kind: Sensitive::Secret,
        pattern: r"(?i)\bbasic\s+([A-Za-z0-9+/]{8,}={0,2})",
        holds: checks::basic,
    },
    // A password in a link: https://user:password@host/.
    Rule {
        kind: Sensitive::Secret,
        pattern: r"(?i)\b[a-z][a-z0-9+.-]{1,15}://[^\s:/?#@\[\]]{1,128}:([^\s/?#@\[\]]{1,128})@",
        holds: checks::any,
    },
    // A secret in a link's query: ?token=..., &api_key=..., &sig=...
    Rule {
        kind: Sensitive::Secret,
        pattern: concat!(
            r"(?i)[?&](?:password|passwd|pwd|pass|secret|client_secret|token|access_token|refresh_token|id_token",
            r"|api_key|apikey|api-key|key|sig|signature|x-amz-signature|x-amz-credential|code)=([^&#\s'<>\x22]{6,})"
        ),
        holds: checks::any,
    },
    // A password beside its name: password: ..., "api_key": "...", client_secret=...
    Rule {
        kind: Sensitive::Secret,
        pattern: concat!(
            r"(?i)(?:password|passwd|pwd|passphrase|secret|api[_-]?key|access[_-]?token|auth[_-]?token",
            r"|refresh[_-]?token|private[_-]?key)['\x22]?\s*[:=]\s*['\x22]?([^\s'\x22,;&<>\[\]{}()]{6,})"
        ),
        holds: checks::password,
    },
    Rule {
        kind: Sensitive::Email,
        pattern: r"(?i)\b[a-z0-9][a-z0-9._%+-]{0,63}@[a-z0-9](?:[a-z0-9-]{0,62}\.)+[a-z]{2,24}\b",
        holds: checks::any,
    },
    Rule {
        kind: Sensitive::Iban,
        pattern: r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]){11,30}\b",
        holds: checks::iban,
    },
    Rule {
        kind: Sensitive::Card,
        pattern: r"\b\d(?:[ -]?\d){12,18}\b",
        holds: checks::card,
    },
    Rule {
        kind: Sensitive::NationalId,
        pattern: r"\b\d{3}-\d{2}-\d{4}\b",
        holds: checks::ssn,
    },
    Rule {
        kind: Sensitive::NationalId,
        pattern: r"\b\d{3}\.\d{3}\.\d{3}-\d{2}\b",
        holds: checks::cpf,
    },
    Rule {
        kind: Sensitive::NationalId,
        pattern: r"\b[2-9]\d{3}[ -]\d{4}[ -]\d{4}\b",
        holds: checks::aadhaar,
    },
    Rule {
        kind: Sensitive::NationalId,
        pattern: r"\b(?:\d{8}|[XYZ]\d{7})-?[A-Z]\b",
        holds: checks::dni,
    },
    Rule {
        kind: Sensitive::Ip,
        pattern: r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b",
        holds: checks::any,
    },
    Rule {
        kind: Sensitive::Phone,
        // From a `#` on, so that an order's `#1001 199.00` is refused whole rather than read from its second digit.
        pattern: r"#?(?:\+|\b)\d[\d ().-]{6,18}\d\b",
        holds: checks::phone,
    },
];

fn compiled() -> &'static [Option<Regex>] {
    static ALL: OnceLock<Vec<Option<Regex>>> = OnceLock::new();
    ALL.get_or_init(|| RULES.iter().map(|r| Regex::new(r.pattern).ok()).collect())
}

/// One thing found: its kind and where it is (bytes of the text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub kind: Sensitive,
    pub start: usize,
    pub end: usize,
}

/// What of `kinds` the text holds, in order, none overlapping another: where two would, the more particular kind is
/// kept (see [`RULES`]).
pub fn find(text: &str, kinds: &[Sensitive]) -> Vec<Hit> {
    let mut kept: Vec<Hit> = Vec::new();
    for (rule, re) in RULES.iter().zip(compiled()) {
        let Some(re) = re.as_ref().filter(|_| kinds.contains(&rule.kind)) else {
            continue;
        };
        for caps in re.captures_iter(text) {
            let Some(m) = caps.get(1).or_else(|| caps.get(0)) else {
                continue;
            };
            let hit = Hit {
                kind: rule.kind,
                start: m.start(),
                end: m.end(),
            };
            // A card's or a phone's digits that are part of a decimal number are a number.
            let a_number = matches!(rule.kind, Sensitive::Card | Sensitive::Phone) && in_a_number(text, &hit);
            // In the order looked for: a later hit overlapping a kept one is let go.
            if !a_number
                && (rule.holds)(m.as_str())
                && kept.iter().all(|k| hit.end <= k.start || hit.start >= k.end)
            {
                kept.push(hit);
            }
        }
    }
    kept.sort_by_key(|h| h.start);
    kept
}

/// Whether a hit is the digits of a decimal number: those after its point, or before it. A tool's computed rate,
/// `0.02702702702702703`, has digits after its point that pass the Luhn check: it was masked as `0.[card 1]`, and
/// the model read a card where the rate was (2026-12-08).
fn in_a_number(text: &str, hit: &Hit) -> bool {
    let mut before = text.get(..hit.start).unwrap_or("").chars().rev();
    let mut after = text.get(hit.end..).unwrap_or("").chars();
    let point_before = before.next() == Some('.') && before.next().is_some_and(|c| c.is_ascii_digit());
    let point_after = after.next() == Some('.') && after.next().is_some_and(|c| c.is_ascii_digit());
    point_before || point_after
}

/// The text with each hit replaced by its kind in brackets: `[email]`, `[card]`.
pub fn mask(text: &str, hits: &[Hit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for hit in hits {
        out.push_str(text.get(from..hit.start).unwrap_or_default());
        out.push('[');
        out.push_str(hit.kind.label());
        out.push(']');
        from = hit.end;
    }
    out.push_str(text.get(from..).unwrap_or_default());
    out
}

/// The hosts of the links in a text (`http://`, `https://` and `www.` ones), small letters.
pub fn link_hosts(text: &str) -> Vec<String> {
    static LINK: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(re) = LINK
        .get_or_init(|| Regex::new(r#"(?i)\b(?:https?://|www\.)[^\s<>"'()\[\]{}]+"#).ok())
        .as_ref()
    else {
        return Vec::new();
    };
    re.find_iter(text)
        .filter_map(|m| {
            let s = m.as_str();
            let rest = s.split_once("://").map_or(s, |(_, r)| r);
            let host = rest.split(['/', '?', '#']).next()?;
            let host = host.rsplit('@').next()?.split(':').next()?;
            (!host.is_empty()).then(|| host.trim_end_matches('.').to_ascii_lowercase())
        })
        .collect()
}

/// Whether `host` is one of `allowed` or under one (`help.shop.example` under `shop.example`).
pub fn allowed(host: &str, allowed: &[String]) -> bool {
    allowed
        .iter()
        .any(|a| host == a || host.strip_suffix(a.as_str()).is_some_and(|r| r.ends_with('.')))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<&'static str> {
        find(text, &Sensitive::ALL)
            .iter()
            .map(|h| h.kind.name())
            .collect()
    }

    #[test]
    fn personal_data_is_found_by_its_shape_and_its_check() {
        assert_eq!(kinds("Write to ann.lee@mail.example today"), ["email"]);
        assert_eq!(kinds("Call +1 (555) 010-0199 after six"), ["phone"]);
        assert_eq!(kinds("Card 4111 1111 1111 1111 expires"), ["card"]);
        assert_eq!(
            kinds("Card 4111 1111 1111 1112 is wrong"),
            Vec::<&str>::new(),
            "fails Luhn: not a card"
        );
        // A decimal number's digits are not a card, though they pass the Luhn check, before its point or after it.
        assert_eq!(
            kinds(r#"{"variant_rate":0.02702702702702703}"#),
            Vec::<&str>::new()
        );
        assert_eq!(kinds("4111111111111111.5 units"), Vec::<&str>::new());
        assert_eq!(
            kinds("Card 4111111111111111. Thanks"),
            ["card"],
            "a sentence's full stop"
        );
        assert_eq!(kinds("Pay to GB82 WEST 1234 5698 7654 32 now"), ["iban"]);
        // Failing mod 97 it is no IBAN (its digits may still read as a phone number).
        assert!(!kinds("Pay to GB82 WEST 1234 5698 7654 33 now").contains(&"iban"));
        assert_eq!(kinds("from 192.168.10.4 at noon"), ["ip"]);
        assert_eq!(kinds("order A-12 for 3 cups, 12.50 each"), Vec::<&str>::new());
        assert_eq!(
            kinds("due 2026-12-04, or 04.12.2026"),
            Vec::<&str>::new(),
            "dates are no phone numbers"
        );
        let phone_only = find("from 192.168.10.4", &[Sensitive::Phone]);
        assert!(phone_only.is_empty(), "nor is an IP address");
    }

    #[test]
    fn secret_keys_are_found_before_the_digits_in_them() {
        // Made-up keys, written in two pieces: no line of the source has a key's shape, for secret scanners to
        // stop on.
        assert_eq!(kinds("key sk-made-up-0123456789abcdefghij please"), ["secret"]);
        assert_eq!(kinds(concat!("AKIA", "ABCDEFGHIJKLMNOP")), ["secret"]);
        assert_eq!(
            kinds(concat!("token ghp_", "0123456789abcdefghijklmnopqrstuvwxyz")),
            ["secret"]
        );
        assert_eq!(
            kinds(concat!(
                "-----BEGIN RSA PRIVATE",
                " KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----"
            )),
            ["secret"]
        );
        assert_eq!(kinds("sk_live_4111111111111111111111"), ["secret"], "not a card");
    }

    #[test]
    fn a_mask_says_the_kind_and_keeps_the_rest() {
        let text = "Mail ann@mail.example or call 555 010 0199.";
        let hits = find(text, &[Sensitive::Email, Sensitive::Phone]);
        assert_eq!(mask(text, &hits), "Mail [email] or call [phone].");
        assert_eq!(
            mask(text, &find(text, &[Sensitive::Email])),
            "Mail [email] or call 555 010 0199."
        );
    }

    #[test]
    fn links_are_read_by_their_host_and_allowed_under_a_domain() {
        let hosts = link_hosts(
            "See https://help.shop.example/a?b=1, www.other.example and http://user@x.example:8080/",
        );
        assert_eq!(hosts, ["help.shop.example", "www.other.example", "x.example"]);
        let ok = vec!["shop.example".to_owned()];
        assert!(allowed("help.shop.example", &ok));
        assert!(allowed("shop.example", &ok));
        assert!(!allowed("evilshop.example", &ok));
    }
}
