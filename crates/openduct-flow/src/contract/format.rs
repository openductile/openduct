// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a text field of a contract must look like, beside its type: `format: datetime` and the others.

use serde_json::Value as Json;

/// A text field's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// An instant with its offset, as RFC 3339 writes it: `2026-12-14T09:30:00+01:00`.
    DateTime,
    /// A day: `2026-12-14`.
    Date,
    /// A time zone by its IANA name: `Europe/Berlin`.
    TimeZone,
    Email,
    /// An `http` or `https` address.
    Url,
    Uuid,
}

pub(crate) const FORMATS: &str = "datetime, date, timezone, email, url or uuid";

impl Format {
    pub(crate) fn read(name: &str) -> Option<Self> {
        Some(match name {
            "datetime" | "date-time" => Self::DateTime,
            "date" => Self::Date,
            "timezone" => Self::TimeZone,
            "email" => Self::Email,
            "url" | "uri" => Self::Url,
            "uuid" => Self::Uuid,
            _ => return None,
        })
    }

    /// Its name, as JSON Schema's `format` gives it.
    pub fn schema_name(self) -> &'static str {
        match self {
            Self::DateTime => "date-time",
            Self::Date => "date",
            Self::TimeZone => "timezone",
            Self::Email => "email",
            Self::Url => "uri",
            Self::Uuid => "uuid",
        }
    }

    /// What a value of it looks like, as a field's problem says it.
    pub(crate) fn said(self) -> &'static str {
        match self {
            Self::DateTime => "a date and time with its offset, as 2026-12-14T09:30:00+01:00",
            Self::Date => "a date, as 2026-12-14",
            Self::TimeZone => "a time zone by its name, as Europe/Berlin",
            Self::Email => "an email address",
            Self::Url => "an http or https address",
            Self::Uuid => "a UUID",
        }
    }

    /// Whether `value` is text of this format.
    pub fn holds(self, value: &Json) -> bool {
        let Some(s) = value.as_str() else { return false };
        match self {
            Self::DateTime => chrono::DateTime::parse_from_rfc3339(s).is_ok(),
            Self::Date => s.len() == 10 && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok(),
            Self::TimeZone => s.parse::<chrono_tz::Tz>().is_ok(),
            Self::Email => email(s),
            Self::Url => reqwest::Url::parse(s).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty())
            }),
            Self::Uuid => uuid(s),
        }
    }
}

/// An address with one `@`, something before it and a domain with a dot after it, no spaces.
fn email(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && s.len() <= 254
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !s.chars().any(char::is_whitespace)
}

/// Five groups of hex digits, 8-4-4-4-12.
fn uuid(s: &str) -> bool {
    let groups: Vec<&str> = s.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.chars().all(|c| c.is_ascii_hexdigit()))
}
