// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an action refuses before anything is sent: an input it needs that came empty (a value the event did not
//! have), and what its `refuse` says of the inputs it was given - a file larger than the service takes, which would
//! only be sent to be refused. `refuse` is an expression over `input` alone, giving the words to fail the step with,
//! or null; one under `by:` takes the place of the action's for a credential of that sign-in (a plan that takes
//! larger files).

use openduct_expr::{Env, Value};

use super::definition::{Action, AppDef};

/// The step's `inputs` checked for `action` of `app`, with a credential of the sign-in `sign_in`: the inputs its
/// request is made of (those it marks `one_line` on one line, see [`super::one_line`]), or an error in plain words,
/// naming the app and the action, when it is refused.
pub(super) fn before_sending(
    app: &AppDef,
    action: &Action,
    sign_in: &str,
    inputs: &Value,
) -> Result<Value, String> {
    let inputs = super::one_line::given(app, action, inputs)?;
    for input in action.inputs.iter().filter(|i| i.required) {
        let given = match &inputs {
            Value::Record(r) => r.get(&input.name),
            _ => None,
        };
        let empty = match given {
            None | Some(Value::Null) => true,
            Some(Value::Text(t)) => t.trim().is_empty(),
            Some(_) => false,
        };
        if empty {
            return Err(format!(
                "{}'s {} needs {} ({}): it came empty",
                app.name, action.label, input.name, input.label
            ));
        }
    }
    let refuse = action
        .by
        .iter()
        .find(|(id, _)| id == sign_in)
        .and_then(|(_, o)| o.refuse.as_ref())
        .or(action.refuse.as_ref());
    let Some(refuse) = refuse else {
        return Ok(inputs);
    };
    let names = vec![("input".to_owned(), inputs.clone())];
    let env = Env {
        value: &Value::Null,
        message: &Value::Null,
        names: &names,
    };
    let said = refuse.evaluate(&env).map_err(|e| {
        format!(
            "{}'s {}: its refuse could not be worked out: {e}",
            app.name, action.label
        )
    })?;
    let words = crate::template::as_text(&said);
    if matches!(said, Value::Null) || words.trim().is_empty() {
        return Ok(inputs);
    }
    Err(format!("{}'s {}: {}", app.name, action.label, words.trim()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::super::AppDef;
    use super::before_sending;
    use openduct_expr::Value;

    const PICTURES: &str = r#"
app: refuse_test
name: Pictures
hosts: [api.pictures.example]
base_url: https://api.pictures.example
sign_in:
  - { id: refuse_test, label: A free key, fields: [{ name: key, label: The key, secret: true }], headers: { key: "{{ credential.key }}" } }
  - { id: refuse_test_pro, label: A paid key, fields: [{ name: key, label: The key, secret: true }], headers: { key: "{{ credential.key }}" } }
actions:
  read:
    label: Read a picture
    method: POST
    path: /read
    body: multipart
    inputs:
      - { name: file, label: The picture, kind: record, required: true }
      - { name: note, label: A note }
    send: { file: "{{ input.file }}", note: "{{ input.note }}" }
    refuse: "input.file.size > 1000 ? 'the file is ' + string(input.file.size) + ' bytes, more than 1000' : null"
    by:
      refuse_test_pro: { refuse: "input.file.size > 5000 ? 'more than 5000 bytes' : null" }
"#;

    fn file(size: u64) -> Value {
        Value::from_json(
            &json!({ "file": { "file": "m/1", "name": "a.png", "type": "image/png", "size": size } }),
        )
    }

    #[test]
    fn a_file_larger_than_the_sign_in_takes_is_refused_in_the_action_s_words() {
        let app = AppDef::parse(PICTURES, "pictures.yaml").unwrap();
        let (_, read) = app.action(Some("read")).unwrap();
        assert!(before_sending(&app, read, "refuse_test", &file(1000)).is_ok());
        let e = before_sending(&app, read, "refuse_test", &file(1001)).unwrap_err();
        assert_eq!(
            e,
            "Pictures's Read a picture: the file is 1001 bytes, more than 1000"
        );
        // A paid key's own limit takes the place of the action's.
        assert!(before_sending(&app, read, "refuse_test_pro", &file(4000)).is_ok());
        let e = before_sending(&app, read, "refuse_test_pro", &file(6000)).unwrap_err();
        assert!(e.ends_with(": more than 5000 bytes"), "{e}");
        // An input it needs that came empty is said first.
        let e = before_sending(&app, read, "refuse_test", &Value::from_json(&json!({}))).unwrap_err();
        assert!(e.contains("needs file") && e.contains("came empty"), "{e}");
    }

    #[test]
    fn a_recording_shows_a_refusal_with_no_exchange_and_a_form_s_parts_as_they_are_sent() {
        let app = AppDef::parse(PICTURES, "pictures.yaml").unwrap();
        let recording = |size: u64, rest: &str| {
            format!(
                "action: read\ncredential: {{ key: k1 }}\ninput: {{ file: {{ file: m/1, name: a.png, type: image/png, size: {size} }} }}\n{rest}"
            )
        };
        let check = |text: String| super::super::recorded::check(&app, &text, "t.yaml");
        // Refused before anything is sent: no exchange, and the words it is refused with.
        check(recording(2000, "exchanges: []\nerror: more than 1000\n")).unwrap();
        let e = check(recording(500, "exchanges: []\nerror: more than 1000\n")).unwrap_err();
        assert!(e.contains("none recorded, but the action sends a request"), "{e}");
        // The parts: the file as the run's file, and no part for what was left empty.
        let sent = "exchanges:\n  - sent: { body: { file: { file: m/1, name: a.png, type: image/png, size: 500 } } }\n    \
                    answer: { body: { id: p1 } }\nresult: { id: p1 }\n";
        check(recording(500, sent)).unwrap();
    }

    #[test]
    fn a_refuse_reads_the_inputs_alone() {
        let reads_key = PICTURES.replace(
            "refuse: \"input.file.size > 1000",
            "refuse: \"credential.key == 'x' || input.file.size > 1000",
        );
        let e = AppDef::parse(&reads_key, "pictures.yaml").unwrap_err();
        assert!(e.contains("actions.read.refuse: reads credential"), "{e}");
        let e = AppDef::parse(
            &PICTURES.replace("input.file.size > 5000", "value.size > 5000"),
            "pictures.yaml",
        )
        .unwrap_err();
        assert!(e.contains("by.refuse_test_pro.refuse: reads value"), "{e}");
    }
}
