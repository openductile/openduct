// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Calendars (iCalendar, `.ics`): the events read - what, where, when (a time in a named zone given with its offset,
//! a day for an all-day event), who organises and who comes, how it repeats - and events written, as calendar
//! programs import them. Lines folded and unfolded, texts escaped, as the format says (RFC 5545).

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Utc};
use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::csv::MAX_ROWS;

/// The deepest components are nested in a calendar read.
const MAX_DEPTH: usize = 20;
/// The longest line a calendar is written with, in bytes, before it goes on on the next.
const FOLD: usize = 75;

/// A time as a calendar gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    /// A whole day: an all-day event's.
    Day(NaiveDate),
    /// A time on no clock in particular, or in a zone not known here.
    Local(NaiveDateTime),
    /// A time in a zone, with its offset there.
    Zoned(DateTime<FixedOffset>),
    Utc(DateTime<Utc>),
}

impl When {
    fn shown(self) -> String {
        match self {
            Self::Day(d) => d.format("%Y-%m-%d").to_string(),
            Self::Local(t) => t.format("%Y-%m-%dT%H:%M:%S").to_string(),
            Self::Zoned(t) => t.format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
            Self::Utc(t) => t.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        }
    }

    fn plus(self, d: Duration) -> Option<Self> {
        Some(match self {
            Self::Day(day) => Self::Day(day.checked_add_signed(d)?),
            Self::Local(t) => Self::Local(t.checked_add_signed(d)?),
            Self::Zoned(t) => Self::Zoned(t.checked_add_signed(d)?),
            Self::Utc(t) => Self::Utc(t.checked_add_signed(d)?),
        })
    }
}

/// A zone by the name a calendar gives it: `Europe/Berlin`, or a name with a path before it.
fn zone(name: &str) -> Option<chrono_tz::Tz> {
    let name = name.trim().trim_matches('"');
    let parts: Vec<&str> = name.split('/').collect();
    (0..parts.len()).find_map(|i| parts.get(i..).and_then(|p| p.join("/").parse().ok()))
}

/// A property's value as a time: `20261204`, `20261204T090000Z`, or a time in the zone its `TZID` names.
fn when(value: &str, tzid: Option<&str>) -> Option<When> {
    let value = value.trim();
    if value.len() == 8 {
        return NaiveDate::parse_from_str(value, "%Y%m%d").ok().map(When::Day);
    }
    if let Some(utc) = value.strip_suffix('Z') {
        let t = NaiveDateTime::parse_from_str(utc, "%Y%m%dT%H%M%S").ok()?;
        return Some(When::Utc(t.and_utc()));
    }
    let t = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S").ok()?;
    Some(
        match tzid
            .and_then(zone)
            .and_then(|z| z.from_local_datetime(&t).earliest())
        {
            Some(zoned) => When::Zoned(zoned.fixed_offset()),
            None => When::Local(t),
        },
    )
}

/// A length of time as a calendar writes it: `PT1H30M`, `P1D`, `P2W`, `-PT15M`.
fn duration(text: &str) -> Option<Duration> {
    let text = text.trim();
    let (sign, rest) = match text.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let rest = rest.strip_prefix('P')?;
    let (mut seconds, mut number, mut in_time) = (0i64, String::new(), false);
    for c in rest.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' if number.len() < 9 => number.push(c),
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: i64 = std::mem::take(&mut number).parse().ok()?;
                seconds += n * match (c, in_time) {
                    ('W', _) => 604_800,
                    ('D', _) => 86_400,
                    ('H', true) => 3_600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
            _ => return None,
        }
    }
    Some(Duration::seconds(sign * seconds))
}

/// A text value with its escapes undone: `\,` `\;` `\\` and `\n` for a new line.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// A content line's parameters: each name (in capitals) and value.
type Params = Vec<(String, String)>;

/// A content line: its name, its parameters, its value.
fn property(line: &str) -> Option<(String, Params, &str)> {
    let mut quoted = false;
    let colon = line.char_indices().find_map(|(i, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        (c == ':' && !quoted).then_some(i)
    })?;
    let (head, value) = (line.get(..colon)?, line.get(colon + 1..)?);
    let mut parts = Vec::new();
    let (mut part, mut quoted) = (String::new(), false);
    for c in head.chars() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => parts.push(std::mem::take(&mut part)),
            c => part.push(c),
        }
    }
    parts.push(part);
    let mut parts = parts.into_iter();
    let name = parts.next()?.trim().to_ascii_uppercase();
    let params = parts
        .filter_map(|p| {
            p.split_once('=')
                .map(|(k, v)| (k.trim().to_ascii_uppercase(), v.to_owned()))
        })
        .collect();
    Some((name, params, value))
}

fn param<'p>(params: &'p [(String, String)], name: &str) -> Option<&'p str> {
    params.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

/// An address without its `mailto:`.
fn address(value: &str) -> String {
    let v = value.trim();
    v.get(..7)
        .filter(|p| p.eq_ignore_ascii_case("mailto:"))
        .map_or(v, |_| v.get(7..).unwrap_or_default())
        .to_owned()
}

/// One event, as it is read.
#[derive(Default)]
struct Event {
    fields: serde_json::Map<String, Json>,
    start: Option<When>,
    end: Option<When>,
    length: Option<Duration>,
    attendees: Vec<Json>,
    categories: Vec<Json>,
}

impl Event {
    fn take(&mut self, name: &str, params: &[(String, String)], value: &str) {
        let text = |k: &str| (k.to_owned(), json!(unescape(value)));
        let (key, v) = match name {
            "UID" => text("uid"),
            "SUMMARY" => text("summary"),
            "DESCRIPTION" => text("description"),
            "LOCATION" => text("location"),
            "URL" => text("url"),
            "STATUS" => ("status".to_owned(), json!(value.trim().to_ascii_uppercase())),
            "RRULE" => ("recurrence".to_owned(), json!(value.trim())),
            "CREATED" | "LAST-MODIFIED" => (
                if name == "CREATED" { "created" } else { "updated" }.to_owned(),
                when(value, None).map_or(Json::Null, |w| json!(w.shown())),
            ),
            "DTSTART" | "DTEND" => {
                let tzid = param(params, "TZID");
                if let (Some(z), "DTSTART") = (tzid, name) {
                    self.fields
                        .insert("timezone".to_owned(), json!(z.trim_matches('"')));
                }
                let at = when(value, tzid);
                if name == "DTSTART" {
                    self.start = at;
                } else {
                    self.end = at;
                }
                return;
            }
            "DURATION" => {
                self.length = duration(value);
                return;
            }
            "ORGANIZER" => {
                if let Some(n) = param(params, "CN") {
                    self.fields.insert("organizer_name".to_owned(), json!(n.trim()));
                }
                ("organizer".to_owned(), json!(address(value)))
            }
            "ATTENDEE" => {
                self.attendees.push(json!({
                    "email": address(value),
                    "name": param(params, "CN").map(str::trim),
                    "response": param(params, "PARTSTAT").map(str::to_ascii_lowercase),
                }));
                return;
            }
            "CATEGORIES" => {
                self.categories.extend(
                    value
                        .split(',')
                        .map(|c| unescape(c.trim()))
                        .filter(|c| !c.is_empty())
                        .map(Json::from),
                );
                return;
            }
            _ => return,
        };
        self.fields.insert(key, v);
    }

    fn done(mut self) -> Json {
        let all_day = matches!(self.start, Some(When::Day(_)));
        let end = self.end.or_else(|| {
            let start = self.start?;
            match (self.length, start) {
                (Some(d), _) => start.plus(d),
                (None, When::Day(_)) => start.plus(Duration::days(1)),
                (None, _) => Some(start),
            }
        });
        let mut out = serde_json::Map::new();
        for key in ["uid", "summary", "description", "location"] {
            out.insert(key.to_owned(), self.fields.remove(key).unwrap_or(Json::Null));
        }
        out.insert(
            "start".to_owned(),
            self.start.map_or(Json::Null, |w| json!(w.shown())),
        );
        out.insert("end".to_owned(), end.map_or(Json::Null, |w| json!(w.shown())));
        out.insert("all_day".to_owned(), json!(all_day));
        for key in ["timezone", "status", "organizer", "organizer_name"] {
            out.insert(key.to_owned(), self.fields.remove(key).unwrap_or(Json::Null));
        }
        out.insert("attendees".to_owned(), Json::Array(self.attendees));
        out.insert("categories".to_owned(), Json::Array(self.categories));
        for key in ["url", "recurrence", "created", "updated"] {
            out.insert(key.to_owned(), self.fields.remove(key).unwrap_or(Json::Null));
        }
        Json::Object(out)
    }
}

/// A calendar's events, its name, and how many: `{events, count, calendar}`.
pub(super) fn read(text: &str) -> Result<Json, String> {
    if !text
        .trim_start()
        .get(..15)
        .is_some_and(|s| s.eq_ignore_ascii_case("BEGIN:VCALENDAR"))
    {
        return Err("not a calendar (iCalendar): it does not start with BEGIN:VCALENDAR".to_owned());
    }
    // Lines unfolded: a line that starts with a space or a tab goes on the one before.
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        match (raw.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => lines.push(raw.to_owned()),
        }
    }
    let (mut within, mut events, mut event) = (Vec::<String>::new(), Vec::new(), None::<Event>);
    let mut calendar = Json::Null;
    for line in &lines {
        let Some((name, params, value)) = property(line) else {
            continue;
        };
        match name.as_str() {
            "BEGIN" => {
                if within.len() >= MAX_DEPTH {
                    return Err(format!("a calendar nested more than {MAX_DEPTH} deep"));
                }
                let component = value.trim().to_ascii_uppercase();
                if component == "VEVENT" {
                    event = Some(Event::default());
                }
                within.push(component);
            }
            "END" => {
                if within.pop().as_deref() == Some("VEVENT")
                    && let Some(done) = event.take()
                {
                    if events.len() >= MAX_ROWS {
                        return Err(format!("a calendar of more than {MAX_ROWS} events"));
                    }
                    events.push(done.done());
                }
            }
            "X-WR-CALNAME" if within.len() == 1 => calendar = json!(unescape(value)),
            _ => {
                if let (Some(e), Some("VEVENT")) = (event.as_mut(), within.last().map(String::as_str)) {
                    e.take(&name, &params, value);
                }
            }
        }
    }
    Ok(json!({ "events": events, "count": events.len(), "calendar": calendar }))
}

/// Text as a calendar writes it: `\`, `;`, `,` and new lines escaped.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | ';' | ',' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A line, folded at 75 bytes (a character never cut), each part ended by CRLF.
fn fold(line: &str, into: &mut String) {
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > FOLD {
            into.push_str("\r\n ");
            width = 1;
        }
        into.push(c);
        width += c.len_utf8();
    }
    into.push_str("\r\n");
}

/// A field of an event to write, as text; nothing when it is blank.
fn text_of(event: &openduct_expr::Record, key: &str) -> Option<String> {
    event
        .get(key)
        .filter(|v| !matches!(v, Value::Null))
        .map(Value::to_text)
        .filter(|t| !t.trim().is_empty())
}

/// A time to write: a day for an all-day event, a time in UTC, or a time on no clock in particular.
fn time_to_write(text: &str, zone_name: Option<&str>, at: &str) -> Result<(String, bool), String> {
    let text = text.trim();
    let wrong = || format!("{at}: a day or a time, as 2026-12-04 or 2026-12-04T09:00:00Z - not {text:?}");
    if let Ok(day) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Ok((format!(";VALUE=DATE:{}", day.format("%Y%m%d")), true));
    }
    if let Ok(t) = DateTime::parse_from_rfc3339(text) {
        return Ok((
            format!(":{}", t.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")),
            false,
        ));
    }
    let local = [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ]
    .iter()
    .find_map(|f| NaiveDateTime::parse_from_str(text, f).ok())
    .ok_or_else(wrong)?;
    match zone_name {
        Some(name) => {
            let tz = name
                .trim()
                .parse::<chrono_tz::Tz>()
                .map_err(|_| format!("{at}: {name:?} is not a time zone, as Europe/Berlin"))?;
            let utc = tz
                .from_local_datetime(&local)
                .earliest()
                .ok_or_else(wrong)?
                .with_timezone(&Utc);
            Ok((format!(":{}", utc.format("%Y%m%dT%H%M%SZ")), false))
        }
        None => Ok((format!(":{}", local.format("%Y%m%dT%H%M%S")), false)),
    }
}

/// An attendee or organiser as a property's tail: `;CN="Name":mailto:address`.
fn person(value: &Value) -> Option<String> {
    let (email, name) = match value {
        Value::Record(r) => (
            r.get("email").map(Value::to_text)?,
            r.get("name").map(Value::to_text),
        ),
        Value::Null => return None,
        other => (other.to_text(), None),
    };
    let email = address(&email);
    if email.is_empty() || email.contains(['\r', '\n']) {
        return None;
    }
    let name = name
        .map(|n| {
            n.chars()
                .filter(|c| *c != '"' && !c.is_control())
                .collect::<String>()
        })
        .filter(|n| !n.trim().is_empty());
    Some(match name {
        Some(n) => format!(";CN=\"{}\":mailto:{email}", n.trim()),
        None => format!(":mailto:{email}"),
    })
}

/// Events as a calendar: each a record with `start` and as many of `summary`, `end`, `description`, `location`,
/// `uid`, `timezone`, `status`, `organizer`, `attendees`, `categories`, `url` and `recurrence` as it has.
pub(super) fn write(events: &Value, now: DateTime<Utc>) -> Result<Vec<u8>, String> {
    let list = match events {
        Value::List(items) => items.as_slice(),
        Value::Null => &[],
        other => return Err(format!("rows: a list of events, not {}", other.describe())),
    };
    if list.len() > MAX_ROWS {
        return Err(format!("rows: at most {MAX_ROWS} events"));
    }
    let mut out = String::new();
    for line in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//OpenDuct//Calendar//EN",
        "CALSCALE:GREGORIAN",
    ] {
        fold(line, &mut out);
    }
    let stamp = now.format("%Y%m%dT%H%M%SZ").to_string();
    for (i, item) in list.iter().enumerate() {
        let at = format!("rows[{i}]");
        let Value::Record(event) = item else {
            return Err(format!("{at}: an event, as a record with start and summary"));
        };
        let start = text_of(event, "start").ok_or_else(|| {
            format!("{at}.start: when the event starts, as 2026-12-04 or 2026-12-04T09:00:00Z")
        })?;
        let zone_name = text_of(event, "timezone");
        let (start_line, all_day) = time_to_write(&start, zone_name.as_deref(), &format!("{at}.start"))?;
        let uid = text_of(event, "uid").unwrap_or_else(|| {
            let digest = ring::digest::digest(&ring::digest::SHA256, item.to_json().as_bytes());
            let hex: String = digest
                .as_ref()
                .iter()
                .take(12)
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("{hex}@openduct")
        });
        let mut lines = vec![
            "BEGIN:VEVENT".to_owned(),
            format!("UID:{}", escape(&uid)),
            format!("DTSTAMP:{stamp}"),
            format!("DTSTART{start_line}"),
        ];
        if let Some(end) = text_of(event, "end") {
            let (end_line, end_day) = time_to_write(&end, zone_name.as_deref(), &format!("{at}.end"))?;
            if end_day != all_day {
                return Err(format!(
                    "{at}.end: a day when start is a day, a time when start is a time"
                ));
            }
            lines.push(format!("DTEND{end_line}"));
        }
        for (key, name) in [
            ("summary", "SUMMARY"),
            ("description", "DESCRIPTION"),
            ("location", "LOCATION"),
        ] {
            if let Some(t) = text_of(event, key) {
                lines.push(format!("{name}:{}", escape(&t)));
            }
        }
        if let Some(url) = text_of(event, "url") {
            lines.push(format!("URL:{}", url.trim().replace(['\r', '\n'], "")));
        }
        if let Some(status) = text_of(event, "status") {
            let status = status.trim().to_ascii_uppercase();
            if !["TENTATIVE", "CONFIRMED", "CANCELLED"].contains(&status.as_str()) {
                return Err(format!(
                    "{at}.status: tentative, confirmed or cancelled - not {status:?}"
                ));
            }
            lines.push(format!("STATUS:{status}"));
        }
        if let Some(rule) = text_of(event, "recurrence") {
            let rule = rule.trim().trim_start_matches("RRULE:");
            let has_frequency = rule.starts_with("FREQ=") || rule.contains(";FREQ=");
            if !has_frequency
                || !rule
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "=;,:+-".contains(c))
            {
                return Err(format!(
                    "{at}.recurrence: a rule, as FREQ=WEEKLY;BYDAY=MO - not {rule:?}"
                ));
            }
            lines.push(format!("RRULE:{rule}"));
        }
        if let Some(tail) = event.get("organizer").and_then(person) {
            lines.push(format!("ORGANIZER{tail}"));
        }
        let attendees = match event.get("attendees") {
            Some(Value::List(people)) => people.to_vec(),
            Some(Value::Null) | None => Vec::new(),
            Some(one) => vec![one.clone()],
        };
        for tail in attendees.iter().filter_map(person) {
            lines.push(format!("ATTENDEE;ROLE=REQ-PARTICIPANT{tail}"));
        }
        let categories: Vec<String> = match event.get("categories") {
            Some(Value::List(c)) => c.iter().map(Value::to_text).collect(),
            Some(Value::Null) | None => Vec::new(),
            Some(one) => one.to_text().split(',').map(str::to_owned).collect(),
        };
        let categories: Vec<String> = categories
            .iter()
            .map(|c| escape(c.trim()))
            .filter(|c| !c.is_empty())
            .collect();
        if !categories.is_empty() {
            lines.push(format!("CATEGORIES:{}", categories.join(",")));
        }
        lines.push("END:VEVENT".to_owned());
        for line in &lines {
            fold(line, &mut out);
        }
    }
    fold("END:VCALENDAR", &mut out);
    Ok(out.into_bytes())
}

#[cfg(test)]
#[path = "ics_tests.rs"]
mod tests;
