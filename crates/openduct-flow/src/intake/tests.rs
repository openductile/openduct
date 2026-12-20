// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An intake conversation turn by turn, with no model: where the rules want a message's words read, the test gives
//! the model's answer as a recording would, and where they do not, a test that gives one fails - so each tap, yes,
//! skip and restart is shown to ask no model.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use serde_json::{Value as Json, json};

use super::rules::{self, Given, Outcome, Read};
use super::*;

fn settings() -> Json {
    json!({
        "key": "{{ value.from }}",
        "message": "{{ value.text }}",
        "choice": "{{ value.button_id }}",
        "credential": "model",
        "fields": [
            { "name": "unit", "ask": "Which flat or unit is it?", "type": "string" },
            { "name": "issue_type", "ask": "What kind of problem is it?", "choices": ["Plumbing", "Electrical", "Heating", "Appliance", "Other"] },
            { "name": "description", "ask": "Please describe the problem." },
            { "name": "urgency", "ask": "How urgent is it?", "choices": ["Emergency", "Soon", "Can wait"] },
            { "name": "photo", "ask": "Can you send a photo? (or say skip)", "type": "file", "required": false },
        ],
        "attempts": 2,
        "restart_words": ["start over", "restart", "reset"],
        "confirm": true,
        "expires": "2d",
    })
}

fn read_step(settings: Json) -> Result<IntakeStep, String> {
    let w = crate::model::Workflow::from_json(
        &json!({ "format": 2, "name": "Intake", "trigger": "manual", "steps": [{ "name": "report", "intake": settings }] }),
        None,
    )?;
    match &w.steps[0].kind {
        crate::model::Kind::Extra(e) => match &**e {
            crate::extra_steps::ExtraStep::Intake(i) => Ok((**i).clone()),
            _ => panic!("not an intake step"),
        },
        _ => panic!("not an intake step"),
    }
}

/// A conversation with one sender, its record kept between turns as a store would keep it.
struct Talk {
    step: IntakeStep,
    record: Option<Json>,
    now: i64,
    /// How many turns asked for the model's reading.
    asked_model: usize,
}

impl Talk {
    fn new(step: IntakeStep) -> Self {
        Self {
            step,
            record: None,
            now: 1_796_000_000_000,
            asked_model: 0,
        }
    }

    /// One message: `found` is the model's answer, when the rules have its words read (and must be none when not).
    fn turn(&mut self, given: Given, found: Option<Json>) -> (Outcome, Read) {
        let (record, fresh) = rules::begin(&self.step, self.record.as_ref(), self.now);
        let plain = rules::read_plainly(&self.step, &record, &given);
        let read = plain.read.clone();
        let found = match (&read, found) {
            (Read::Words, Some(answer)) => {
                self.asked_model += 1;
                Some(answer.as_object().cloned().unwrap())
            }
            (Read::Words, None) => panic!(
                "the rules want {:?} read by the model: give its answer",
                given.message
            ),
            (other, Some(_)) => panic!(
                "no model is asked for {:?}: the rules read it as {other:?}",
                given
            ),
            (_, None) => None,
        };
        let mut out = rules::turn(&self.step, record, fresh, plain, found, self.now);
        rules::note_message(&mut out.record, &given);
        self.record = Some(out.record.to_json());
        self.now += 60_000;
        (out, read)
    }

    fn say(&mut self, message: &str, found: Option<Json>) -> Outcome {
        let given = Given {
            message: message.to_owned(),
            ..Given::default()
        };
        self.turn(given, found).0
    }

    fn tap(&mut self, choice: &str) -> Outcome {
        let given = Given {
            choice: choice.to_owned(),
            ..Given::default()
        };
        self.turn(given, None).0
    }

    fn kept(&self) -> Json {
        self.record.clone().unwrap()
    }
}

fn ids(out: &Outcome) -> Vec<String> {
    out.buttons
        .iter()
        .map(|b| b["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_conversation_goes_field_by_field_to_done_asking_the_model_only_for_words() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    let first = talk.say("Hello", Some(json!({})));
    assert_eq!(first.stage, "asking");
    assert_eq!(first.reply.text(), "Which flat or unit is it?");
    assert_eq!(first.record.asked.as_deref(), Some("unit"));
    assert!(first.buttons.is_empty());

    let unit = talk.say("12B", Some(json!({ "unit": "12B" })));
    assert_eq!(unit.found, json!({ "unit": "12B" }).as_object().cloned().unwrap());
    assert_eq!(unit.reply.text(), "What kind of problem is it?");
    assert_eq!(
        ids(&unit),
        ["Plumbing", "Electrical", "Heating", "Appliance", "Other"]
    );

    // A tapped button fills its field: no model.
    let kind = talk.tap("Plumbing");
    assert_eq!(kind.record.fields["issue_type"], "Plumbing");
    assert_eq!(kind.reply.text(), "Please describe the problem.");

    talk.say(
        "The kitchen tap drips all night",
        Some(json!({ "description": "The kitchen tap drips all night" })),
    );
    // A choice written as it is - case and marks aside - is read without a model too.
    let urgency = talk.say("soon!", None);
    assert_eq!(urgency.record.fields["urgency"], "Soon");
    assert_eq!(urgency.reply.text(), "Can you send a photo? (or say skip)");
    assert_eq!(urgency.record.asked.as_deref(), Some("photo"));

    // A field that need not be filled is passed with a skip word, and the summary asks for a yes.
    let summary = talk.say("skip", None);
    assert_eq!(summary.stage, "confirm");
    assert_eq!(
        summary.reply.text(),
        "Please check:\nUnit: 12B\nIssue type: Plumbing\nDescription: The kitchen tap drips all night\nUrgency: \
         Soon\n\nIs this right? Reply yes, or say what to change."
    );
    assert_eq!(ids(&summary), ["yes", "change"]);
    // The values are never pieces a model may word.
    assert!(
        !summary
            .reply
            .wordable()
            .iter()
            .any(|w| w.contains("12B") || w.contains("drips"))
    );

    let done = talk.tap("yes");
    assert_eq!(done.stage, "done");
    assert_eq!(done.reply.text(), "Thank you, that is everything.");
    assert_eq!(
        talk.asked_model, 3,
        "only the three messages whose words needed reading"
    );

    // Every turn is in the history: the message, what was found, what was asked next.
    let history = talk.kept()["history"].as_array().cloned().unwrap();
    assert_eq!(history.len(), 7);
    assert_eq!(history[1]["message"], "12B");
    assert_eq!(history[1]["found"], json!({ "unit": "12B" }));
    assert_eq!(history[1]["asked"], "unit");
    assert_eq!(history[1]["next"], "issue_type");
    assert_eq!(history[2]["choice"], "Plumbing");

    // After done, the sender's next message begins another record.
    let again = talk.say("Hi again", Some(json!({})));
    assert_eq!(again.stage, "asking");
    assert_eq!(again.record.turn, 1);
    assert!(again.record.fields.is_empty());
}

#[test]
fn three_fields_in_one_message_are_all_taken_and_the_next_empty_one_is_asked() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    let out = talk.say(
        "Flat 12, the boiler stopped and there is no hot water, it is an emergency",
        Some(json!({ "unit": "12", "issue_type": "heating", "description": "the boiler stopped, no hot water", "urgency": "EMERGENCY" })),
    );
    assert_eq!(out.found.len(), 4);
    assert_eq!(
        out.record.fields["issue_type"], "Heating",
        "a choice as the step writes it"
    );
    assert_eq!(out.record.fields["urgency"], "Emergency");
    assert_eq!(out.record.asked.as_deref(), Some("photo"));
    assert_eq!(out.reply.text(), "Can you send a photo? (or say skip)");
}

#[test]
fn a_correction_replaces_a_value_and_counts_no_attempt() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say(
        "Flat 12, a leak",
        Some(json!({ "unit": "12", "issue_type": "Plumbing", "description": "a leak" })),
    );
    let out = talk.say("actually it's flat 14", Some(json!({ "unit": "14" })));
    assert_eq!(out.record.fields["unit"], "14");
    assert_eq!(out.record.asked.as_deref(), Some("urgency"));
    assert!(out.record.attempts.is_empty(), "{:?}", out.record.attempts);
    assert_eq!(
        out.reply.text(),
        "How urgent is it?",
        "asked again, not told it was not understood"
    );
}

#[test]
fn a_tapped_choice_fills_its_field_with_no_model_even_from_an_earlier_question() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say("Unit 3", Some(json!({ "unit": "3" })));
    let (out, read) = talk.turn(
        Given {
            choice: "Electrical".into(),
            ..Given::default()
        },
        None,
    );
    assert_eq!(read, Read::Fill("issue_type".into(), json!("Electrical")));
    assert_eq!(out.record.asked.as_deref(), Some("description"));
    // A button of an earlier question, tapped late: the one field whose choices have it.
    let late = talk.tap("Can wait");
    assert_eq!(late.record.fields["urgency"], "Can wait");
    assert_eq!(
        late.record.asked.as_deref(),
        Some("description"),
        "still the field asked"
    );
    assert_eq!(talk.asked_model, 1);
}

#[test]
fn a_choice_that_is_not_one_is_not_filled_and_counts_an_attempt() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say("Unit 3", Some(json!({ "unit": "3" })));
    let out = talk.say("the roof", Some(json!({ "issue_type": "Roof" })));
    assert!(out.record.fields.get("issue_type").is_none());
    assert_eq!(
        out.refused["issue_type"],
        "\"Roof\" is not one of Plumbing, Electrical, Heating, Appliance, Other"
    );
    assert_eq!(out.record.attempts["issue_type"], 1);
    assert_eq!(
        out.reply.text(),
        "Sorry, I did not get that. What kind of problem is it?"
    );
    assert_eq!(ids(&out).len(), 5, "the choices offered again");
}

#[test]
fn two_tries_that_give_nothing_hand_the_conversation_to_a_person_who_keeps_it() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say("hello", Some(json!({})));
    let first = talk.say("what?", Some(json!({})));
    assert_eq!(first.stage, "asking");
    assert_eq!(first.record.attempts["unit"], 1);
    assert_eq!(
        first.reply.text(),
        "Sorry, I did not get that. Which flat or unit is it?"
    );
    let second = talk.say("I don't know", Some(json!({})));
    assert_eq!(second.stage, "hand_off");
    assert_eq!(
        second.reply.text(),
        "Thank you. Someone from our team will take it from here."
    );
    assert_eq!(second.record.asked, None);
    // Handed off: what the person sends next is kept for whoever takes it, with no model and nothing said.
    let (after, read) = talk.turn(
        Given {
            message: "hello??".into(),
            ..Given::default()
        },
        None,
    );
    assert_eq!(read, Read::Held);
    assert_eq!(after.stage, "hand_off");
    assert_eq!(after.reply.text(), "");
    assert_eq!(
        talk.kept()["history"].as_array().unwrap().last().unwrap()["message"],
        "hello??"
    );
}

#[test]
fn a_restart_word_clears_the_record_and_asks_the_first_question_again() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say(
        "Flat 9, the fridge",
        Some(json!({ "unit": "9", "issue_type": "Appliance" })),
    );
    let out = talk.say("Start over!", None);
    assert_eq!(out.stage, "restarted");
    assert!(out.record.fields.is_empty());
    assert_eq!(out.record.asked.as_deref(), Some("unit"));
    assert_eq!(out.reply.text(), "Let us start again. Which flat or unit is it?");
}

#[test]
fn a_record_untouched_past_its_time_starts_afresh() {
    let step = read_step(settings()).unwrap();
    let mut talk = Talk::new(step.clone());
    talk.say("Flat 9", Some(json!({ "unit": "9" })));
    let kept = talk.kept();
    let (_, fresh) = rules::begin(&step, Some(&kept), talk.now + 60_000);
    assert_eq!(fresh, rules::Fresh::No);
    let three_days = 3 * 86_400_000;
    let (record, fresh) = rules::begin(&step, Some(&kept), talk.now + three_days);
    assert_eq!(fresh, rules::Fresh::Expired);
    assert!(record.fields.is_empty() && record.turn == 0);
    // What was kept but is not a record (a store's own leftovers) starts afresh too.
    assert_eq!(
        rules::begin(&step, Some(&json!([1, 2])), talk.now).1,
        rules::Fresh::New
    );
}

#[test]
fn a_summary_corrected_is_shown_again_and_a_yes_ends_it() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say(
        "Flat 12, heating broken, no rush",
        Some(json!({ "unit": "12", "issue_type": "Heating", "description": "heating broken", "urgency": "Can wait" })),
    );
    let summary = talk.say("no", None);
    assert_eq!(summary.stage, "confirm");
    let corrected = talk.say("Sorry, it is flat 14 not 12", Some(json!({ "unit": "14" })));
    assert_eq!(corrected.stage, "confirm");
    assert!(
        corrected.reply.text().contains("Unit: 14\n"),
        "{}",
        corrected.reply.text()
    );
    assert_eq!(corrected.record.confirm_attempts, 0);
    let done = talk.say("Yes", None);
    assert_eq!(done.stage, "done");
    assert_eq!(done.record.fields["unit"], "14");
}

#[test]
fn change_offers_the_fields_and_the_one_chosen_is_asked_again() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say(
        "Flat 12, heating broken, no rush",
        Some(json!({ "unit": "12", "issue_type": "Heating", "description": "heating broken", "urgency": "Can wait" })),
    );
    talk.say("skip", None);
    let change = talk.tap("change");
    assert_eq!(change.stage, "confirm");
    assert_eq!(change.reply.text(), "What should be changed?");
    assert_eq!(ids(&change)[0], "change:unit");
    let unit = talk.tap("change:urgency");
    assert_eq!(unit.stage, "asking");
    assert_eq!(unit.reply.text(), "How urgent is it?");
    let back = talk.tap("Emergency");
    assert_eq!(back.stage, "confirm");
    assert!(back.reply.text().contains("Urgency: Emergency"));
    // A field's label typed after "change" asks it again too.
    talk.tap("change");
    assert_eq!(talk.say("unit", None).record.asked.as_deref(), Some("unit"));
}

#[test]
fn a_summary_answered_with_nothing_counts_tries_too() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say(
        "Flat 12, heating broken, no rush",
        Some(json!({ "unit": "12", "issue_type": "Heating", "description": "heating broken", "urgency": "Can wait" })),
    );
    talk.say("skip", None);
    let first = talk.say("hmm", Some(json!({})));
    assert_eq!(first.stage, "confirm");
    assert!(
        first
            .reply
            .text()
            .starts_with("Sorry, I did not get that. Please check:")
    );
    assert_eq!(talk.say("hmm", Some(json!({}))).stage, "hand_off");
}

#[test]
fn with_no_model_the_message_answers_the_field_asked() {
    let mut settings = settings();
    settings.as_object_mut().unwrap().remove("credential");
    let step = read_step(settings).unwrap();
    let mut talk = Talk::new(step.clone());
    talk.say("Hi", Some(json!({})));
    let record = rules::Record::from_json(&talk.kept()).unwrap();
    assert_eq!(
        rules::stand_in(&step, &record, "Flat 7"),
        json!({ "unit": "Flat 7" }).as_object().cloned().unwrap()
    );
    // Nothing asked yet, or a summary shown: the rules alone read nothing.
    let fresh = rules::Record::from_json(&json!({ "fields": {} })).unwrap();
    assert!(rules::stand_in(&step, &fresh, "Flat 7").is_empty());
}

#[test]
fn a_file_fills_the_field_that_takes_one() {
    let mut talk = Talk::new(read_step(settings()).unwrap());
    talk.say(
        "Flat 1 leak",
        Some(json!({ "unit": "1", "issue_type": "Plumbing", "description": "leak", "urgency": "Soon" })),
    );
    let (out, read) = talk.turn(
        Given {
            file: Some(json!({ "id": "media-1" })),
            ..Given::default()
        },
        None,
    );
    assert_eq!(read, Read::Nothing);
    assert_eq!(out.record.fields["photo"], json!({ "id": "media-1" }));
    assert_eq!(out.stage, "confirm");
    assert!(out.reply.text().contains("Photo: (a file)"));
}

#[test]
fn the_settings_are_read_with_what_they_need() {
    let step = read_step(settings()).unwrap();
    assert_eq!(step.attempts, 2);
    assert_eq!(step.expires, std::time::Duration::from_secs(2 * 86_400));
    assert_eq!(step.fields[1].label, "Issue type");
    assert_eq!(
        step.store,
        crate::agent::MemoryStore::Table {
            table: "intake".into()
        }
    );
    let with = |more: Json| {
        let mut s = settings();
        for (k, v) in more.as_object().unwrap() {
            s.as_object_mut().unwrap().insert(k.clone(), v.clone());
        }
        read_step(s)
    };
    assert_eq!(
        with(json!({ "store": { "table": "maintenance_intake" } }))
            .unwrap()
            .store,
        crate::agent::MemoryStore::Table {
            table: "maintenance_intake".into()
        }
    );
    assert_eq!(
        with(json!({ "store": { "store": "redis", "credential": "cache" } }))
            .unwrap()
            .store,
        crate::agent::MemoryStore::Redis {
            credential: "cache".into()
        }
    );
    for (bad, says) in [
        (json!({ "fields": [] }), "fields: the fields it fills"),
        (
            json!({ "fields": [{ "name": "unit" }] }),
            "ask: the question that asks for it",
        ),
        (
            json!({ "fields": [{ "name": "a", "ask": "A?" }, { "name": "a", "ask": "A?" }] }),
            "is named twice",
        ),
        (
            json!({ "fields": [{ "name": "a", "ask": "A?", "choices": ["x", "X"] }] }),
            "is there twice",
        ),
        (
            json!({ "fields": [{ "name": "a", "ask": "A?", "type": "number", "choices": ["1"] }] }),
            "is a string",
        ),
        (
            json!({ "fields": [{ "name": "a", "ask": "A?", "type": "money" }] }),
            "type: string, number",
        ),
        (json!({ "attempts": 0 }), "attempts: the tries"),
        (json!({ "expires": "10s" }), "expires: how long"),
        (
            json!({ "store": { "store": "files" } }),
            "broker, postgres, redis, mongodb or table",
        ),
        (
            json!({ "texts": { "hello": "Hi" } }),
            "texts.hello: not one of the step's words",
        ),
        (json!({ "colour": "blue" }), "colour: not a setting of intake"),
        (json!({ "key": "" }), "key: whose conversation"),
    ] {
        let e = with(bad.clone()).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
    let mut no_model = settings();
    no_model.as_object_mut().unwrap().remove("credential");
    no_model
        .as_object_mut()
        .unwrap()
        .insert("word_with_model".into(), json!(true));
    assert!(
        read_step(no_model)
            .unwrap_err()
            .contains("word_with_model: the model")
    );
}
