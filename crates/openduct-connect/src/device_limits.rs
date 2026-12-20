// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `limits:` on a connector that writes to a device: the bounds a message's fields must be within, and how many
//! messages may be written in a while. A message outside them is not written, and goes to `on_error.topic` with the
//! reason, so a wrong value from upstream (a model's, a person's, a bug's) stops here and not at the machine.
//!
//! ```yaml
//! to:
//!   ros2:
//!     topic: /cmd_vel
//!     type: geometry_msgs/msg/Twist
//!     limits:
//!       fields:
//!         linear.x: { min: -0.5, max: 0.5 }
//!         mode: { one_of: [idle, run] }
//!       rate: 10/s
//! ```
//!
//! These limits are the pipeline's own, on top of whatever the device enforces; they do not replace a machine's
//! safety system. A field a message leaves out is not checked: the device's own default applies.

use std::collections::VecDeque;
use std::time::Duration;

use openduct_pipeline::{Connector, Setting};
use serde_json::{Map, Value as Json};
use tokio::time::Instant;

/// The sinks that take `limits:`: those that write to devices.
pub(crate) const DEVICE_SINKS: &[&str] = &["mqtt", "serial", "bacnet", "can", "ros2", "device_connect"];
/// The most fields one `limits:` names.
const MAX_FIELDS: usize = 100;
/// The most values a `one_of` lists.
const MAX_CHOICES: usize = 100;
/// The most messages a `rate` allows in its while.
const MAX_RATE: u32 = 10_000;

/// A connector's `limits:` (or an agent's device tools'), with what it has let through lately.
#[derive(Debug, Clone)]
pub struct DeviceLimits {
    fields: Vec<Field>,
    rate: Option<Rate>,
    /// When the messages let through within the last `rate.per` were let through, oldest first.
    passed: VecDeque<Instant>,
}

#[derive(Debug, Clone)]
struct Field {
    /// As written, for the reasons given.
    name: String,
    path: Vec<Step>,
    rule: Rule,
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Key(String),
    Index(usize),
}

#[derive(Debug, Clone)]
enum Rule {
    Range { min: Option<f64>, max: Option<f64> },
    OneOf(Vec<String>),
}

#[derive(Debug, Clone, Copy)]
struct Rate {
    most: u32,
    per: Duration,
    /// As written: `10/s`.
    shown: (u32, char),
}

/// The connector without its `limits:`, and the limits read from it; the connector as it is when it has none.
pub(crate) fn take(connector: &Connector) -> Result<(Connector, Option<DeviceLimits>), String> {
    let Some((_, setting)) = connector.settings.iter().find(|(n, _)| n == "limits") else {
        return Ok((connector.clone(), None));
    };
    let at = format!("{}.limits", connector.path);
    if !DEVICE_SINKS.contains(&connector.kind.as_str()) {
        return Err(format!(
            "{at}: is for the connectors that write to devices ({})",
            DEVICE_SINKS.join(", ")
        ));
    }
    let limits = DeviceLimits::read(setting, &at, &[])?;
    let mut rest = connector.clone();
    rest.settings.retain(|(n, _)| n != "limits");
    Ok((rest, Some(limits)))
}

impl DeviceLimits {
    /// `limits:` as written at `at`; `more` names the other settings the caller reads from it itself (an agent's
    /// `functions`), which are let pass here.
    pub(crate) fn read(setting: &Setting, at: &str, more: &[&str]) -> Result<Self, String> {
        let Setting::Map(items) = setting else {
            return Err(format!(
                "{at}: fields and rate: fields: {{linear.x: {{min: -0.5, max: 0.5}}}}, rate: 10/s"
            ));
        };
        let mut limits = Self {
            fields: Vec::new(),
            rate: None,
            passed: VecDeque::new(),
        };
        for (name, value) in items {
            match name.as_str() {
                "fields" => limits.fields = fields(value, &format!("{at}.fields"))?,
                "rate" => limits.rate = Some(rate(value, &format!("{at}.rate"))?),
                other if more.contains(&other) => {}
                other => {
                    return Err(format!(
                        "{at}.{other}: is not a limit: the limits are fields and rate"
                    ));
                }
            }
        }
        if limits.fields.is_empty() && limits.rate.is_none() && more.is_empty() {
            return Err(format!("{at}: names fields, a rate, or both"));
        }
        Ok(limits)
    }

    /// Limits written as JSON (an agent's `limits`), as they are under a pipeline's `to:`; `more` names the other
    /// settings the caller reads itself, which are let pass.
    pub fn from_json(value: &Json, at: &str, more: &[&str]) -> Result<Self, String> {
        Self::read(&setting(value), at, more)
    }

    /// Whether a message (its bytes, as the sink would write them) may be written now; if it may, it counts
    /// against the rate.
    pub(crate) fn check(&mut self, value: &[u8]) -> Result<(), String> {
        if !self.fields.is_empty() {
            let message: Json = serde_json::from_slice(value).map_err(|_| {
                "the message is not JSON, and limits.fields names fields in it: not written".to_owned()
            })?;
            self.check_fields(&message)
                .map_err(|why| format!("{why}: not written"))?;
        }
        self.count(Instant::now(), "messages")
            .map_err(|why| format!("{why}: not written"))
    }

    /// Whether `params` are within the fields' bounds, counting nothing: a test run's call, which is shown, not made.
    pub fn check_params(&self, params: &Map<String, Json>) -> Result<(), String> {
        self.check_fields(&Json::Object(params.clone()))
            .map_err(|why| format!("{why}: not called"))
    }

    /// Whether a call with `params` (an agent's) may be made now; if it may, it counts against the rate.
    pub fn check_call(&mut self, params: &Map<String, Json>) -> Result<(), String> {
        let params = Json::Object(params.clone());
        self.check_fields(&params)
            .and_then(|()| self.count(Instant::now(), "calls"))
            .map_err(|why| format!("{why}: not called"))
    }

    /// Whether a value's fields are within their bounds: why not, if not.
    fn check_fields(&self, message: &Json) -> Result<(), String> {
        for field in &self.fields {
            let Some(value) = find(message, &field.path) else {
                continue;
            };
            field
                .rule
                .allows(value)
                .map_err(|why| format!("{} {why} (limits.fields)", field.name))?;
        }
        Ok(())
    }

    /// Count a message (or a call: `what`) against the rate at `now`, refusing it past the rate.
    fn count(&mut self, now: Instant, what: &str) -> Result<(), String> {
        let Some(rate) = self.rate else {
            return Ok(());
        };
        while self
            .passed
            .front()
            .is_some_and(|t| now.duration_since(*t) >= rate.per)
        {
            self.passed.pop_front();
        }
        if self.passed.len() >= rate.most as usize {
            let (n, unit) = rate.shown;
            return Err(format!(
                "more than {n} {} in {} (limits.rate: {n}/{unit})",
                if n == 1 { what.trim_end_matches('s') } else { what },
                match unit {
                    's' => "a second",
                    'm' => "a minute",
                    _ => "an hour",
                }
            ));
        }
        self.passed.push_back(now);
        Ok(())
    }
}

impl Rule {
    fn allows(&self, value: &Json) -> Result<(), String> {
        match self {
            Self::Range { min, max } => {
                let Some(n) = value.as_f64() else {
                    return Err(format!("is {}, not a number", shown(value)));
                };
                if let Some(min) = min
                    && n < *min
                {
                    return Err(format!("is {n}, below its limit of {min}"));
                }
                if let Some(max) = max
                    && n > *max
                {
                    return Err(format!("is {n}, above its limit of {max}"));
                }
                Ok(())
            }
            Self::OneOf(choices) => {
                let fits = |c: &String| match value {
                    Json::String(s) => s == c,
                    Json::Bool(b) => c == if *b { "true" } else { "false" },
                    Json::Number(n) => c.parse::<f64>().ok() == n.as_f64(),
                    Json::Null => c == "null",
                    _ => false,
                };
                if choices.iter().any(fits) {
                    Ok(())
                } else {
                    Err(format!("is {}, not one of {}", shown(value), choices.join(", ")))
                }
            }
        }
    }
}

/// A value, short, for a reason.
/// JSON as a pipeline file's setting would read: numbers and booleans as their text.
fn setting(value: &Json) -> Setting {
    match value {
        Json::Object(map) => Setting::Map(map.iter().map(|(k, v)| (k.clone(), setting(v))).collect()),
        Json::Array(list) => Setting::List(list.iter().map(setting).collect()),
        Json::String(s) => Setting::Text(s.clone()),
        Json::Null => Setting::Text(String::new()),
        other => Setting::Text(other.to_string()),
    }
}

fn shown(value: &Json) -> String {
    let s = value.to_string();
    if s.chars().count() > 40 {
        format!("{}...", s.chars().take(40).collect::<String>())
    } else {
        s
    }
}

fn find<'a>(mut at: &'a Json, path: &[Step]) -> Option<&'a Json> {
    for step in path {
        at = match step {
            Step::Key(k) => at.as_object()?.get(k)?,
            Step::Index(i) => at.as_array()?.get(*i)?,
        };
    }
    Some(at)
}

/// `linear.x`, `points[0].x`, `[2]`.
fn path(text: &str) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    for part in text.split('.') {
        let (key, mut rest) = part.split_once('[').map_or((part, ""), |(k, r)| (k, r));
        if !key.is_empty() {
            steps.push(Step::Key(key.to_owned()));
        } else if part.is_empty() {
            return None;
        }
        if !rest.is_empty() {
            rest = rest.strip_suffix(']')?;
            for index in rest.split("][") {
                steps.push(Step::Index(index.parse().ok()?));
            }
        }
    }
    (!steps.is_empty() && text.len() <= 256).then_some(steps)
}

fn fields(setting: &Setting, at: &str) -> Result<Vec<Field>, String> {
    let Setting::Map(items) = setting else {
        return Err(format!(
            "{at}: each field by its path, with min and max or one_of: linear.x: {{min: -0.5, max: 0.5}}"
        ));
    };
    if items.len() > MAX_FIELDS {
        return Err(format!("{at}: names at most {MAX_FIELDS} fields"));
    }
    items
        .iter()
        .map(|(name, rule)| {
            let here = format!("{at}.{name}");
            let path = path(name)
                .ok_or_else(|| format!("{here}: is not a field's path, such as linear.x or points[0].x"))?;
            Ok(Field {
                name: name.clone(),
                path,
                rule: rule_of(rule, &here)?,
            })
        })
        .collect()
}

fn rule_of(setting: &Setting, at: &str) -> Result<Rule, String> {
    let Setting::Map(items) = setting else {
        return Err(format!("{at}: min and max, or one_of: {{min: 0, max: 100}}"));
    };
    let number = |name: &str| -> Result<Option<f64>, String> {
        match items.iter().find(|(n, _)| n == name).map(|(_, v)| v) {
            None => Ok(None),
            Some(Setting::Text(t)) => t
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Some)
                .ok_or_else(|| format!("{at}.{name}: is a number, not {t:?}")),
            Some(_) => Err(format!("{at}.{name}: is a number")),
        }
    };
    if let Some((other, _)) = items
        .iter()
        .find(|(n, _)| !matches!(n.as_str(), "min" | "max" | "one_of"))
    {
        return Err(format!(
            "{at}.{other}: is not a limit of a field: min, max or one_of"
        ));
    }
    if let Some((_, choices)) = items.iter().find(|(n, _)| n == "one_of") {
        if items.len() > 1 {
            return Err(format!("{at}: one_of, or min and max - not both"));
        }
        let Setting::List(list) = choices else {
            return Err(format!("{at}.one_of: a list of the values allowed: [idle, run]"));
        };
        if list.is_empty() || list.len() > MAX_CHOICES {
            return Err(format!("{at}.one_of: lists from 1 to {MAX_CHOICES} values"));
        }
        let choices = list
            .iter()
            .map(|c| match c {
                Setting::Text(t) => Ok(t.clone()),
                _ => Err(format!("{at}.one_of: a list of single values")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Rule::OneOf(choices));
    }
    let (min, max) = (number("min")?, number("max")?);
    if min.is_none() && max.is_none() {
        return Err(format!("{at}: min, max, or both; or one_of"));
    }
    if let (Some(lo), Some(hi)) = (min, max)
        && lo > hi
    {
        return Err(format!("{at}: min is above max"));
    }
    Ok(Rule::Range { min, max })
}

/// `10/s`, `100/m`, `1000/h`.
fn rate(setting: &Setting, at: &str) -> Result<Rate, String> {
    let wrong = || format!("{at}: so many messages a second, minute or hour: 10/s, 100/m or 1000/h");
    let Setting::Text(text) = setting else {
        return Err(wrong());
    };
    let (n, unit) = text.trim().split_once('/').ok_or_else(wrong)?;
    let most: u32 = n.trim().parse().map_err(|_| wrong())?;
    let (unit, per) = match unit.trim() {
        "s" => ('s', Duration::from_secs(1)),
        "m" => ('m', Duration::from_secs(60)),
        "h" => ('h', Duration::from_secs(3_600)),
        _ => return Err(wrong()),
    };
    if most == 0 || most > MAX_RATE {
        return Err(format!("{at}: from 1 to {MAX_RATE} messages in the while"));
    }
    Ok(Rate {
        most,
        per,
        shown: (most, unit),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Setting {
        Setting::Text(t.to_owned())
    }

    fn map(items: Vec<(&str, Setting)>) -> Setting {
        Setting::Map(items.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }

    fn limits(items: Vec<(&str, Setting)>) -> Result<DeviceLimits, String> {
        DeviceLimits::read(&map(items), "to.ros2.limits", &[])
    }

    fn twist() -> DeviceLimits {
        limits(vec![(
            "fields",
            map(vec![
                ("linear.x", map(vec![("min", text("-0.5")), ("max", text("0.5"))])),
                (
                    "mode",
                    map(vec![(
                        "one_of",
                        Setting::List(vec![text("idle"), text("run"), text("2")]),
                    )]),
                ),
                ("points[1].z", map(vec![("max", text("3"))])),
            ]),
        )])
        .unwrap()
    }

    #[test]
    fn fields_within_their_bounds_pass_and_others_are_refused_with_why() {
        let mut l = twist();
        assert!(l.check(br#"{"linear":{"x":0.2},"mode":"run"}"#).is_ok());
        assert!(
            l.check(br#"{"linear":{"x":-0.5}}"#).is_ok(),
            "a bound itself is within"
        );
        assert!(
            l.check(br#"{"angular":{"z":9}}"#).is_ok(),
            "a field not named is not checked"
        );
        assert!(
            l.check(br#"{"mode":2}"#).is_ok(),
            "a number matches its written form"
        );
        let why = l.check(br#"{"linear":{"x":0.9}}"#).unwrap_err();
        assert_eq!(
            why,
            "linear.x is 0.9, above its limit of 0.5 (limits.fields): not written"
        );
        let why = l.check(br#"{"linear":{"x":-2}}"#).unwrap_err();
        assert!(why.contains("below its limit of -0.5"), "{why}");
        let why = l.check(br#"{"linear":{"x":"fast"}}"#).unwrap_err();
        assert!(why.contains("\"fast\", not a number"), "{why}");
        let why = l.check(br#"{"mode":"turbo"}"#).unwrap_err();
        assert!(why.contains("not one of idle, run, 2"), "{why}");
        let why = l.check(br#"{"points":[{"z":1},{"z":4}]}"#).unwrap_err();
        assert!(why.starts_with("points[1].z is 4"), "{why}");
        let why = l.check(b"forward").unwrap_err();
        assert!(why.contains("not JSON"), "{why}");
    }

    #[test]
    fn a_rate_lets_so_many_through_in_its_while_and_refuses_the_rest() {
        let mut l = limits(vec![("rate", text("2/s"))]).unwrap();
        let start = Instant::now();
        assert!(l.count(start, "messages").is_ok());
        assert!(l.count(start + Duration::from_millis(100), "messages").is_ok());
        let why = l
            .count(start + Duration::from_millis(200), "messages")
            .unwrap_err();
        assert_eq!(why, "more than 2 messages in a second (limits.rate: 2/s)");
        // A refused message does not count: once the first has aged out, one more passes.
        assert!(l.count(start + Duration::from_millis(1_000), "messages").is_ok());
        assert!(l.count(start + Duration::from_millis(1_050), "messages").is_err());
    }

    #[test]
    fn an_agents_limits_read_from_json_and_check_its_calls() {
        let wrote = serde_json::json!({"fields": {"x": {"min": 0, "max": 0.6}, "mode": {"one_of": ["idle", 2]}},
            "rate": "1/m", "functions": ["move_to"]});
        let mut l =
            DeviceLimits::from_json(&wrote, "tools[0].device_connect.limits", &["functions"]).unwrap();
        let params = |v: serde_json::Value| v.as_object().cloned().unwrap();
        let why = l.check_call(&params(serde_json::json!({"x": 0.9}))).unwrap_err();
        assert_eq!(
            why,
            "x is 0.9, above its limit of 0.6 (limits.fields): not called"
        );
        assert!(
            l.check_call(&params(serde_json::json!({"x": 0.6, "mode": 2})))
                .is_ok()
        );
        // Checked, not counted: a call shown, not made.
        assert!(l.check_params(&params(serde_json::json!({"x": 0.1}))).is_ok());
        let why = l.check_params(&params(serde_json::json!({"x": -1}))).unwrap_err();
        assert_eq!(why, "x is -1, below its limit of 0 (limits.fields): not called");
        let why = l.check_call(&params(serde_json::json!({"x": 0.1}))).unwrap_err();
        assert_eq!(why, "more than 1 call in a minute (limits.rate: 1/m): not called");
        let wrong = DeviceLimits::from_json(&serde_json::json!({"rate": 5}), "limits", &[]).unwrap_err();
        assert!(wrong.starts_with("limits.rate:"), "{wrong}");
    }

    #[test]
    fn a_rate_alone_takes_any_bytes() {
        let mut l = limits(vec![("rate", text("5/m"))]).unwrap();
        assert!(l.check(b"\x00\x01 not json").is_ok());
    }

    #[test]
    fn wrong_limits_are_refused_with_where() {
        let wrong = |items| limits(items).unwrap_err();
        assert!(wrong(vec![]).contains("names fields, a rate, or both"));
        assert!(wrong(vec![("speed", text("1"))]).contains("to.ros2.limits.speed: is not a limit"));
        assert!(wrong(vec![("rate", text("10/day"))]).contains("10/s, 100/m or 1000/h"));
        assert!(wrong(vec![("rate", text("0/s"))]).contains("from 1 to"));
        let field = |rule| wrong(vec![("fields", map(vec![("x", rule)]))]);
        assert!(field(map(vec![("min", text("1")), ("max", text("0"))])).contains("min is above max"));
        assert!(field(map(vec![("min", text("low"))])).contains("is a number, not \"low\""));
        assert!(field(map(vec![("above", text("1"))])).contains("x.above: is not a limit of a field"));
        assert!(field(map(vec![])).contains("min, max, or both"));
        let both = map(vec![
            ("one_of", Setting::List(vec![text("a")])),
            ("max", text("1")),
        ]);
        assert!(field(both).contains("not both"));
        let bad_path = wrong(vec![(
            "fields",
            map(vec![("a..b", map(vec![("max", text("1"))]))]),
        )]);
        assert!(bad_path.contains("is not a field's path"), "{bad_path}");
    }

    #[test]
    fn paths_read_keys_and_indexes() {
        assert_eq!(
            path("a.b"),
            Some(vec![Step::Key("a".into()), Step::Key("b".into())])
        );
        assert_eq!(
            path("p[0][2].z"),
            Some(vec![
                Step::Key("p".into()),
                Step::Index(0),
                Step::Index(2),
                Step::Key("z".into())
            ])
        );
        assert_eq!(path("[1]"), Some(vec![Step::Index(1)]));
        assert_eq!(path(""), None);
        assert_eq!(path("a[x]"), None);
        assert_eq!(path("a[1"), None);
    }

    #[test]
    fn only_device_sinks_take_limits() {
        let connector = |kind: &str| Connector {
            language: "cel".to_owned(),
            kind: kind.to_owned(),
            path: format!("to.{kind}"),
            settings: vec![
                ("topic".to_owned(), text("/cmd_vel")),
                ("limits".to_owned(), map(vec![("rate", text("1/s"))])),
            ],
        };
        let (rest, limits) = take(&connector("ros2")).unwrap();
        assert!(limits.is_some());
        assert_eq!(
            rest.settings.len(),
            1,
            "limits is taken out before the sink reads its settings"
        );
        let why = take(&connector("s3")).unwrap_err();
        assert!(
            why.starts_with("to.s3.limits: is for the connectors that write to devices"),
            "{why}"
        );
    }
}
