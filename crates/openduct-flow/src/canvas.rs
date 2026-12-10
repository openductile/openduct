// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Notes and groups on a workflow's canvas: kept with the workflow, read by people, never by a run.
//!
//! ```yaml
//! notes:
//!   - text: Prices come from the rates file, updated every Monday.
//!     step: rate              # beside this step; without one, at the top
//!     colour: yellow          # yellow (unless said), blue, green, orange or grey
//! groups:
//!   - name: Tell the customer
//!     steps: [email_them, text_them]
//!     colour: blue
//! ```
//!
//! [`check`] says what is wrong with them, when a workflow is read; a run never looks at them, so a workflow with
//! notes and groups runs exactly as it does without.

use std::collections::HashSet;

use serde_json::Value as Json;

/// The most notes and groups a workflow has.
pub const MAX_NOTES: usize = 100;
pub const MAX_GROUPS: usize = 50;
/// The longest note and group name, in characters, and the most steps in a group.
pub const MAX_NOTE: usize = 2000;
pub const MAX_GROUP_NAME: usize = 80;
pub const MAX_GROUP_STEPS: usize = 200;
/// The colours a note or a group may be.
pub const COLOURS: &[&str] = &["yellow", "blue", "green", "orange", "grey"];

fn colour(item: &serde_json::Map<String, Json>, at: &str) -> Result<(), String> {
    match item.get("colour") {
        None | Some(Json::Null) => Ok(()),
        Some(Json::String(c)) if COLOURS.contains(&c.as_str()) => Ok(()),
        Some(_) => Err(format!("{at}.colour: one of {}", COLOURS.join(", "))),
    }
}

fn only(item: &serde_json::Map<String, Json>, at: &str, known: &[&str]) -> Result<(), String> {
    match item.keys().find(|k| !known.contains(&k.as_str())) {
        Some(k) => Err(format!("{at}.{k}: not a setting ({})", known.join(", "))),
        None => Ok(()),
    }
}

/// Whether `notes` and `groups` are as a workflow keeps them, naming only the steps in `steps` (every step's name,
/// inside branches and loops too).
pub fn check(notes: Option<&Json>, groups: Option<&Json>, steps: &HashSet<String>) -> Result<(), String> {
    match notes {
        None | Some(Json::Null) => {}
        Some(Json::Array(list)) => {
            if list.len() > MAX_NOTES {
                return Err(format!("notes: at most {MAX_NOTES}"));
            }
            for (n, note) in list.iter().enumerate() {
                let at = format!("notes[{n}]");
                let item = note
                    .as_object()
                    .ok_or_else(|| format!("{at}: a note, as {{text: ..., step: ...}}"))?;
                only(item, &at, &["text", "step", "colour"])?;
                let text = item.get("text").and_then(Json::as_str).unwrap_or_default();
                if text.trim().is_empty() || text.chars().count() > MAX_NOTE {
                    return Err(format!("{at}.text: a note of 1 to {MAX_NOTE} characters"));
                }
                match item.get("step") {
                    None | Some(Json::Null) => {}
                    Some(Json::String(s)) if steps.contains(s) => {}
                    Some(other) => {
                        return Err(format!("{at}.step: {other} is not a step of this workflow"));
                    }
                }
                colour(item, &at)?;
            }
        }
        Some(_) => return Err("notes: a list of notes, as [{text: ..., step: ...}]".to_owned()),
    }
    match groups {
        None | Some(Json::Null) => {}
        Some(Json::Array(list)) => {
            if list.len() > MAX_GROUPS {
                return Err(format!("groups: at most {MAX_GROUPS}"));
            }
            let mut grouped: HashSet<&str> = HashSet::new();
            let mut names: HashSet<String> = HashSet::new();
            for (n, group) in list.iter().enumerate() {
                let at = format!("groups[{n}]");
                let item = group
                    .as_object()
                    .ok_or_else(|| format!("{at}: a group, as {{name: ..., steps: [...]}}"))?;
                only(item, &at, &["name", "steps", "colour"])?;
                let name = item.get("name").and_then(Json::as_str).unwrap_or_default().trim();
                if name.is_empty() || name.chars().count() > MAX_GROUP_NAME {
                    return Err(format!("{at}.name: a name of 1 to {MAX_GROUP_NAME} characters"));
                }
                if !names.insert(name.to_lowercase()) {
                    return Err(format!("{at}.name: another group is called {name:?}"));
                }
                let members = item
                    .get("steps")
                    .and_then(Json::as_array)
                    .filter(|s| !s.is_empty() && s.len() <= MAX_GROUP_STEPS)
                    .ok_or_else(|| format!("{at}.steps: the names of 1 to {MAX_GROUP_STEPS} steps"))?;
                for member in members {
                    let step = member
                        .as_str()
                        .filter(|s| steps.contains(*s))
                        .ok_or_else(|| format!("{at}.steps: {member} is not a step of this workflow"))?;
                    if !grouped.insert(step) {
                        return Err(format!("{at}.steps: {step} is in another group already"));
                    }
                }
                colour(item, &at)?;
            }
        }
        Some(_) => return Err("groups: a list of groups, as [{name: ..., steps: [...]}]".to_owned()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn steps() -> HashSet<String> {
        ["rate", "email_them", "text_them"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    #[test]
    fn notes_and_groups_name_the_workflow_s_steps() {
        let notes = json!([
            { "text": "Prices come from the rates file.", "step": "rate", "colour": "yellow" },
            { "text": "Runs every Monday." }
        ]);
        let groups =
            json!([{ "name": "Tell the customer", "steps": ["email_them", "text_them"], "colour": "blue" }]);
        assert!(check(Some(&notes), Some(&groups), &steps()).is_ok());
        assert!(check(None, None, &steps()).is_ok());
        assert!(check(Some(&json!([])), Some(&Json::Null), &steps()).is_ok());
    }

    #[test]
    fn a_workflow_with_notes_and_groups_runs_as_it_does_without() {
        let plain = r#"
name: Big orders
format: 2
trigger: manual
steps:
  - name: total
    set: { amount: "{{ value.qty * value.price }}" }
  - name: check
    if:
      when: "{{ steps.total.amount > 100 }}"
      then: [ { name: big, set: { size: big } } ]
      else: [ { name: small, set: { size: small } } ]
"#;
        let noted = format!(
            "{plain}notes:\n  - text: Totals in euros.\n    step: total\n  - text: Checked by Ana.\n    colour: green\ngroups:\n  - name: Size it\n    steps: [check, big, small]\n"
        );
        let (a, b) = (
            crate::Workflow::parse(plain).unwrap(),
            crate::Workflow::parse(&noted).unwrap(),
        );
        let event = crate::Event {
            value: openduct_expr::Value::from_json(&json!({ "qty": 3, "price": 50 })),
            details: openduct_expr::Value::Null,
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let ran = |w: &crate::Workflow| {
            let mut record = runtime
                .block_on(crate::run(w, &event, &crate::DryRun::default()))
                .to_json();
            // Times differ from run to run.
            for step in record["steps"].as_array_mut().unwrap() {
                step["ms"] = json!(0);
            }
            record["ms"] = json!(0);
            record
        };
        assert_eq!(ran(&a), ran(&b));
        assert!(
            crate::Workflow::parse(&format!("{plain}groups: [ {{ name: x, steps: [nowhere] }} ]\n")).is_err()
        );
    }

    #[test]
    fn what_is_wrong_is_said() {
        let wrong = |notes: Json, groups: Json| check(Some(&notes), Some(&groups), &steps()).unwrap_err();
        assert!(wrong(json!([{ "text": "" }]), json!([])).contains("notes[0].text"));
        assert!(wrong(json!([{ "text": "x".repeat(MAX_NOTE + 1) }]), json!([])).contains("1 to 2000"));
        assert!(wrong(json!([{ "text": "x", "step": "gone" }]), json!([])).contains("not a step"));
        assert!(wrong(json!([{ "text": "x", "colour": "pink" }]), json!([])).contains("colour: one of"));
        assert!(wrong(json!([{ "text": "x", "x": 1, "y": 2 }]), json!([])).contains("not a setting"));
        assert!(wrong(json!("a note"), json!([])).contains("a list of notes"));
        let many: Vec<Json> = (0..=MAX_NOTES).map(|_| json!({ "text": "x" })).collect();
        assert!(wrong(json!(many), json!([])).contains("at most 100"));
        assert!(wrong(json!([]), json!([{ "name": "a", "steps": [] }])).contains("1 to 200 steps"));
        assert!(wrong(json!([]), json!([{ "name": "", "steps": ["rate"] }])).contains("groups[0].name"));
        assert!(wrong(json!([]), json!([{ "name": "a", "steps": ["nope"] }])).contains("not a step"));
        assert!(
            wrong(
                json!([]),
                json!([{ "name": "a", "steps": ["rate"] }, { "name": "b", "steps": ["rate"] }])
            )
            .contains("in another group")
        );
        assert!(
            wrong(
                json!([]),
                json!([{ "name": "A", "steps": ["rate"] }, { "name": "a", "steps": ["text_them"] }])
            )
            .contains("another group is called")
        );
        let many: Vec<Json> = (0..=MAX_GROUPS)
            .map(|n| json!({ "name": format!("g{n}"), "steps": ["rate"] }))
            .collect();
        assert!(wrong(json!([]), json!(many)).contains("at most 50"));
    }
}
