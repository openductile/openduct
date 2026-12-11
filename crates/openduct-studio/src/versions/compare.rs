// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Two versions of a workflow side by side: every step of each, inside branches, switches and loops too, marked as
//! added, removed, changed or the same, each change with its settings' values before and after; the workflow's own
//! settings that differ; and whether the steps kept are in another order. Steps are told apart by their names (an
//! unnamed one by its kind and its count), and a step's own settings are compared without the steps inside it, so a
//! change inside a branch is that inner step's, not the branch's.

use serde::Serialize;
use serde_json::{Map, Value};

/// The longest value shown, in characters: a longer one ends in `...`.
const MAX_SHOWN: usize = 400;
/// The most steps compared on a side, and the most settings listed for a changed step.
const MAX_STEPS: usize = 2000;
const MAX_FIELDS: usize = 40;
/// How deep steps inside steps are followed.
const MAX_DEPTH: usize = 12;

/// A step of one side, in that side's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Side {
    pub step: String,
    /// Where it is: empty at the top, else the steps it is inside (`Check stock › then`).
    pub place: String,
    pub kind: String,
    /// `added`, `removed`, `changed` or `same`.
    pub change: &'static str,
}

/// A setting of a step or of the workflow, before and after (`None` where it is not set).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Field {
    pub field: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// A step that differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct StepDiff {
    pub step: String,
    pub place: String,
    pub kind: String,
    pub change: &'static str,
    /// For a change: each setting that differs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
}

/// Two definitions compared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Compared {
    pub settings: Vec<Field>,
    pub steps: Vec<StepDiff>,
    pub left: Vec<Side>,
    pub right: Vec<Side>,
    pub reordered: bool,
    pub same: bool,
}

/// A step found in a definition: its name, place, kind, and its own settings without the steps inside it.
struct Found {
    name: String,
    place: String,
    kind: String,
    own: Value,
}

/// The keys of a step that are not its kind.
fn is_common(key: &str) -> bool {
    matches!(key, "name" | "retry" | "on_error")
}

fn kind_of(step: &Value) -> String {
    step.as_object()
        .and_then(|s| s.keys().find(|k| !is_common(k)).cloned())
        .unwrap_or_else(|| "step".to_owned())
}

/// The lists of steps inside a step, each with a label: `then`, `else`, `default`, `steps`, a case's label.
fn inner(step: &Value) -> Vec<(String, &Vec<Value>)> {
    let mut out = Vec::new();
    let Some(Value::Object(settings)) = step.as_object().and_then(|s| s.get(&kind_of(step))) else {
        return out;
    };
    for (key, value) in settings {
        match (key.as_str(), value) {
            ("then" | "else" | "default" | "steps", Value::Array(list)) => out.push((key.clone(), list)),
            ("cases" | "routes" | "branches", Value::Array(cases)) => {
                for (n, case) in cases.iter().enumerate() {
                    if let Some(Value::Array(list)) = case.get("steps") {
                        let label = case
                            .get("label")
                            .or_else(|| case.get("name"))
                            .and_then(Value::as_str)
                            .map_or_else(|| format!("{key} {}", n + 1), str::to_owned);
                        out.push((label, list));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// A step's own settings: the lists of steps inside it left as their count.
fn own(step: &Value) -> Value {
    let mut copy = step.clone();
    let kind = kind_of(step);
    if let Some(Value::Object(settings)) = copy.get_mut(&kind) {
        for (key, value) in settings.iter_mut() {
            match (key.as_str(), &mut *value) {
                ("then" | "else" | "default" | "steps", Value::Array(list)) => {
                    *value = Value::from(format!("{} steps", list.len()));
                }
                ("cases" | "routes" | "branches", Value::Array(cases)) => {
                    for case in cases {
                        if let Some(Value::Array(list)) = case.get("steps") {
                            let n = list.len();
                            if let Some(c) = case.as_object_mut() {
                                c.insert("steps".to_owned(), Value::from(format!("{n} steps")));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    copy
}

fn walk(steps: &[Value], place: &str, depth: usize, out: &mut Vec<Found>) {
    if depth > MAX_DEPTH {
        return;
    }
    for step in steps {
        if out.len() >= MAX_STEPS {
            return;
        }
        let kind = kind_of(step);
        let mut name = step
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let n = out
                    .iter()
                    .filter(|f| f.name.starts_with(&format!("{kind} #")))
                    .count()
                    + 1;
                format!("{kind} #{n}")
            });
        while out.iter().any(|f| f.name == name) {
            name.push('\'');
        }
        out.push(Found {
            name: name.clone(),
            place: place.to_owned(),
            kind,
            own: own(step),
        });
        for (label, list) in inner(step) {
            let at = if place.is_empty() {
                format!("{name} › {label}")
            } else {
                format!("{place} › {name} › {label}")
            };
            walk(list, &at, depth + 1, out);
        }
    }
}

fn steps_of(definition: &Value) -> Vec<Found> {
    let mut out = Vec::new();
    if let Some(Value::Array(steps)) = definition.get("steps") {
        walk(steps, "", 0, &mut out);
    }
    out
}

/// A value as a person reads it: a text as it is, anything else as compact JSON; cut at [`MAX_SHOWN`].
fn shown(value: Option<&Value>) -> Option<String> {
    let text = match value? {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    Some(if text.chars().count() > MAX_SHOWN {
        format!("{}...", text.chars().take(MAX_SHOWN).collect::<String>())
    } else {
        text
    })
}

/// The settings that differ between two records, `prefix.key`, followed into records (not lists) a few levels.
fn fields(prefix: &str, old: Option<&Value>, new: Option<&Value>, depth: usize, out: &mut Vec<Field>) {
    if old == new || out.len() >= MAX_FIELDS {
        return;
    }
    match (old, new) {
        (Some(Value::Object(a)), Some(Value::Object(b))) if depth < 4 => {
            let mut keys: Vec<&String> = a.keys().collect();
            keys.extend(b.keys().filter(|k| !a.contains_key(*k)));
            for key in keys {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                fields(&path, a.get(key), b.get(key), depth + 1, out);
            }
        }
        _ => out.push(Field {
            field: prefix.to_owned(),
            before: shown(old),
            after: shown(new),
        }),
    }
}

/// What changes from `old` to `new`.
pub(crate) fn compare(old: &Value, new: &Value) -> Compared {
    let empty = Map::new();
    let (o, n) = (
        old.as_object().unwrap_or(&empty),
        new.as_object().unwrap_or(&empty),
    );
    let mut settings = Vec::new();
    let mut keys: Vec<&String> = o.keys().collect();
    keys.extend(n.keys().filter(|k| !o.contains_key(*k)));
    for key in keys.into_iter().filter(|k| *k != "steps") {
        let (a, b) = (o.get(key), n.get(key));
        if a != b {
            settings.push(Field {
                field: key.clone(),
                before: shown(a),
                after: shown(b),
            });
        }
    }
    let (before, after) = (steps_of(old), steps_of(new));
    let mut steps = Vec::new();
    let mut left = Vec::new();
    let mut right = Vec::new();
    for b in &before {
        let change = match after.iter().find(|a| a.name == b.name) {
            None => "removed",
            Some(a) if a.own != b.own || a.place != b.place => "changed",
            Some(_) => "same",
        };
        left.push(Side {
            step: b.name.clone(),
            place: b.place.clone(),
            kind: b.kind.clone(),
            change,
        });
        if change == "removed" {
            steps.push(StepDiff {
                step: b.name.clone(),
                place: b.place.clone(),
                kind: b.kind.clone(),
                change,
                fields: Vec::new(),
            });
        }
    }
    for a in &after {
        let change = match before.iter().find(|b| b.name == a.name) {
            None => "added",
            Some(b) if a.own != b.own || a.place != b.place => {
                let mut changed = Vec::new();
                if a.place != b.place {
                    changed.push(Field {
                        field: "place".to_owned(),
                        before: Some(if b.place.is_empty() {
                            "the top".to_owned()
                        } else {
                            b.place.clone()
                        }),
                        after: Some(if a.place.is_empty() {
                            "the top".to_owned()
                        } else {
                            a.place.clone()
                        }),
                    });
                }
                fields("", Some(&b.own), Some(&a.own), 0, &mut changed);
                changed.truncate(MAX_FIELDS);
                steps.push(StepDiff {
                    step: a.name.clone(),
                    place: a.place.clone(),
                    kind: a.kind.clone(),
                    change: "changed",
                    fields: changed,
                });
                "changed"
            }
            Some(_) => "same",
        };
        if change == "added" {
            steps.push(StepDiff {
                step: a.name.clone(),
                place: a.place.clone(),
                kind: a.kind.clone(),
                change,
                fields: Vec::new(),
            });
        }
        right.push(Side {
            step: a.name.clone(),
            place: a.place.clone(),
            kind: a.kind.clone(),
            change,
        });
    }
    let order = |side: &[Found], other: &[Found]| -> Vec<String> {
        side.iter()
            .filter(|s| other.iter().any(|o| o.name == s.name && o.place == s.place))
            .map(|s| s.name.clone())
            .collect()
    };
    let reordered = order(&before, &after) != order(&after, &before);
    let same = settings.is_empty() && steps.is_empty() && !reordered;
    Compared {
        settings,
        steps,
        left,
        right,
        reordered,
        same,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn old() -> Value {
        json!({
            "name": "Orders", "trigger": { "webhook": {} }, "timeout": "10m",
            "steps": [
                { "name": "Check stock", "if": {
                    "condition": "{{ value.stock > 0 }}",
                    "then": [ { "name": "Tell the shop", "slack": { "channel": "#orders", "text": "New order" } } ],
                    "else": [ { "name": "Say sorry", "email": { "to": "{{ value.email }}" } } ]
                } },
                { "name": "Log it", "set": { "logged": true } },
                { "set": { "n": 1 } }
            ]
        })
    }

    #[test]
    fn steps_inside_branches_are_compared_one_by_one() {
        let mut new = old();
        new["timeout"] = json!("20m");
        new["description"] = json!("Orders, told");
        new["steps"][0]["if"]["then"][0]["slack"]["text"] = json!("New order!");
        new["steps"][0]["if"]["else"] = json!([]);
        new["steps"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": "Count", "set": { "count": 1 } }));
        let c = compare(&old(), &new);
        assert!(!c.same);
        assert_eq!(
            c.settings,
            vec![
                Field {
                    field: "timeout".into(),
                    before: Some("10m".into()),
                    after: Some("20m".into())
                },
                Field {
                    field: "description".into(),
                    before: None,
                    after: Some("Orders, told".into())
                },
            ]
        );
        let tell = c.steps.iter().find(|s| s.step == "Tell the shop").unwrap();
        assert_eq!(tell.change, "changed");
        assert_eq!(tell.place, "Check stock › then");
        assert_eq!(
            tell.fields,
            vec![Field {
                field: "slack.text".into(),
                before: Some("New order".into()),
                after: Some("New order!".into())
            }]
        );
        assert!(
            c.steps
                .iter()
                .any(|s| s.step == "Say sorry" && s.change == "removed" && s.place == "Check stock › else")
        );
        assert!(c.steps.iter().any(|s| s.step == "Count" && s.change == "added"));
        // The branch itself changed only in how many steps its else holds.
        let check = c.steps.iter().find(|s| s.step == "Check stock").unwrap();
        assert_eq!(check.fields[0].field, "if.else");
        assert_eq!(check.fields[0].before.as_deref(), Some("1 steps"));
        // Each side in its own order, marked.
        let marks: Vec<(&str, &str)> = c.left.iter().map(|s| (s.step.as_str(), s.change)).collect();
        assert_eq!(
            marks,
            [
                ("Check stock", "changed"),
                ("Tell the shop", "changed"),
                ("Say sorry", "removed"),
                ("Log it", "same"),
                ("set #1", "same"),
            ]
        );
        assert_eq!(
            c.right.last().map(|s| (s.step.as_str(), s.change)),
            Some(("Count", "added"))
        );
        assert!(!c.reordered);
    }

    #[test]
    fn the_same_definition_is_the_same_and_an_order_change_is_said() {
        assert!(compare(&old(), &old()).same);
        let mut new = old();
        new["steps"].as_array_mut().unwrap().swap(0, 1);
        let c = compare(&old(), &new);
        assert!(c.reordered && !c.same && c.steps.is_empty());
    }

    #[test]
    fn a_step_moved_into_a_branch_says_where_from() {
        let mut new = old();
        let log = new["steps"].as_array_mut().unwrap().remove(1);
        new["steps"][0]["if"]["then"].as_array_mut().unwrap().push(log);
        let c = compare(&old(), &new);
        let moved = c.steps.iter().find(|s| s.step == "Log it").unwrap();
        assert_eq!(
            moved.fields[0],
            Field {
                field: "place".into(),
                before: Some("the top".into()),
                after: Some("Check stock › then".into())
            }
        );
    }

    #[test]
    fn long_values_are_cut_and_switch_cases_followed() {
        let a = json!({ "name": "x", "steps": [ { "name": "Route", "switch": { "on": "{{ value.kind }}", "cases": [
            { "label": "refund", "steps": [ { "name": "Refund", "set": { "text": "a" } } ] }
        ] } } ] });
        let mut b = a.clone();
        b["steps"][0]["switch"]["cases"][0]["steps"][0]["set"]["text"] = json!("b".repeat(1000));
        let c = compare(&a, &b);
        let refund = c.steps.iter().find(|s| s.step == "Refund").unwrap();
        assert_eq!(refund.place, "Route › refund");
        let after = refund.fields[0].after.as_deref().unwrap();
        assert!(after.ends_with("...") && after.chars().count() == MAX_SHOWN + 3);
        assert!(
            !c.steps.iter().any(|s| s.step == "Route"),
            "the switch's own settings are the same"
        );
    }

    #[test]
    fn what_is_not_a_definition_compares_as_empty() {
        let c = compare(&Value::Null, &json!({ "name": "x", "steps": [ { "set": {} } ] }));
        assert_eq!(c.steps.len(), 1);
        assert_eq!(c.settings[0].field, "name");
    }
}
