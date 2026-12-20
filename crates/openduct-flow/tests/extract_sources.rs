// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `sources: true` on `extract` and on an `ai` step with a schema, with recorded model answers (no model): each
//! value carries the words it was read from, the step looks for those words in the text itself, and a value the
//! text does not support - an invented row, a blank amount filled in, an amount a thousand times too small - is
//! named, sent to review, or fails the step.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Mutex;

use openduct_expr::Value;
use openduct_flow::{DryRun, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;
type Answer = Box<dyn Fn(&Json, usize) -> Json + Send + Sync>;

/// A stand-in model: each request answered by `answer` (given the request's body and how many came before it) -
/// a text as the chat completions API gives it, or `{status, body}` as it stands - and every request kept.
struct Model {
    answer: Answer,
    sent: Mutex<Vec<Json>>,
    written: Mutex<Vec<String>>,
}

impl Model {
    fn new(answer: impl Fn(&Json, usize) -> Json + Send + Sync + 'static) -> Self {
        Self {
            answer: Box::new(answer),
            sent: Mutex::new(Vec::new()),
            written: Mutex::new(Vec::new()),
        }
    }

    /// Answers each request with the next of `texts`, in turn.
    fn saying(texts: &[&str]) -> Self {
        let texts: Vec<String> = texts.iter().map(|t| (*t).to_owned()).collect();
        Self::new(move |_, n| json!(texts[n.min(texts.len() - 1)]))
    }

    fn sent(&self) -> Vec<Json> {
        self.sent.lock().unwrap().clone()
    }
}

impl Effects for Model {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            assert!(r.url.ends_with("/chat/completions"), "{}", r.url);
            let body: Json = serde_json::from_slice(&r.body.unwrap().1).unwrap();
            let n = {
                let mut sent = self.sent.lock().unwrap();
                sent.push(body.clone());
                sent.len() - 1
            };
            let said = (self.answer)(&body, n);
            let answer = match said {
                Json::String(text) => json!({ "status": 200, "body": {
                    "model": "stand-in-1",
                    "choices": [{ "message": { "content": text }, "finish_reason": "stop" }],
                    "usage": { "prompt_tokens": 10, "completion_tokens": 3 },
                } }),
                other => other,
            };
            Ok(Value::from_json(&answer))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, value: String) -> Pending<'a> {
        Box::pin(async move {
            self.written.lock().unwrap().push(format!("{topic} {value}"));
            Ok(Value::from_json(&json!({ "topic": topic })))
        })
    }

    fn credential(&self, _: &str) -> Result<openduct_flow::Credential, String> {
        Ok(openduct_flow::Credential {
            kind: "ai".to_owned(),
            fields: [
                ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                ("api_key".to_owned(), "key-SECRET".to_owned()),
                ("model".to_owned(), "stand-in-1".to_owned()),
            ]
            .into(),
        })
    }

    fn file<'a>(&'a self, _: &'a str) -> Pending<'a> {
        Box::pin(async { Err("no files".to_owned()) })
    }
}

fn go(workflow: &str, value: Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&value),
        details: Value::from_json(&json!({ "trigger": "webhook" })),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

const PAGE: &str = "ACME Lager GmbH\nRechnung R-417 vom 03.04.2026\nan: Nordwind Handel AG\n\nPos  Artikel            Menge   Betrag\n1    Kugellager 6204        2   1.250,00\n2    Versand\n\nNetto          1.250,00\nGesamt   1.487,50 EUR\nzahlbar bis 25. April 2026";

/// An invoice read with its sources; `more` is further settings of the step.
fn invoice(more: &str) -> String {
    format!(
        r#"
name: Invoice
steps:
  - name: read
    extract:
      credential: model
      text: "{{{{ value.text }}}}"
      sources: true
{more}      schema:
        type: object
        properties:
          supplier: {{ type: string }}
          issued: {{ type: string, format: date }}
          total: {{ type: number }}
          tax: {{ type: number, x-derived: true }}
          lines:
            type: array
            items:
              type: object
              properties:
                item: {{ type: string }}
                amount: {{ type: [number, "null"] }}
  - name: after
    set: {{ review: "{{{{ steps.read.needs_review }}}}", failed: "{{{{ steps.read.error }}}}" }}
"#
    )
}

const GOOD: &str = r#"{"values": {"supplier": "ACME Lager GmbH", "issued": "2026-04-03", "total": 1487.5, "tax": 237.5,
  "lines": [{"item": "Kugellager 6204", "amount": 1250}, {"item": "Versand", "amount": null}]},
 "quotes": {"supplier": "ACME Lager GmbH", "issued": "Rechnung R-417 vom 03.04.2026", "total": "Gesamt 1.487,50 EUR",
  "lines": [{"item": "Kugellager 6204", "amount": "Kugellager 6204 2 1.250,00"}, {"item": "2 Versand", "amount": null}]}}"#;

#[test]
fn each_value_carries_the_words_it_came_from_and_where_they_are() {
    let model = Model::saying(&[GOOD]);
    let record = go(&invoice(""), json!({ "text": PAGE }), &model);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let read = result(&record, "read");
    // `json` is the values alone, as without sources.
    assert_eq!(
        read["json"],
        json!({ "supplier": "ACME Lager GmbH", "issued": "2026-04-03", "total": 1487.5, "tax": 237.5,
                "lines": [{ "item": "Kugellager 6204", "amount": 1250 }, { "item": "Versand", "amount": null }] })
    );
    assert_eq!(read["unsupported"], json!([]));
    assert_eq!(read["needs_review"], false);
    assert_eq!(read["calculated"], json!(["tax"]));
    assert_eq!(
        read["sources"]["total"],
        json!({ "quote": "Gesamt 1.487,50 EUR", "line": 10, "at": 188, "found": true, "matches": true })
    );
    // A quote across the page's runs of spaces (and, the same way, across a line break) is found.
    let line = &read["sources"]["lines"][0]["amount"];
    assert_eq!(
        (&line["line"], &line["found"], &line["matches"]),
        (&json!(6), &json!(true), &json!(true))
    );
    assert_eq!(read["sources"]["lines"][1]["item"]["line"], 7);
    assert!(
        read["sources"]["lines"][1].get("amount").is_none(),
        "nothing to support in a null"
    );
    // The model is asked for the quotes by the step: the workflow's schema has none.
    let system = model.sent()[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        system.contains("the shortest exact quote from the text"),
        "{system}"
    );
    assert_eq!(result(&record, "after")["review"], false);
}

const SLIPS: &str = r#"{"values": {"supplier": "Nordwind Handel AG", "issued": "2026-04-03", "total": 1.4875, "tax": 0.2375,
  "lines": [{"item": "Kugellager 6204", "amount": 1.25}, {"item": "Versand", "amount": 237.5}, {"item": "Rundung", "amount": 0.5}]},
 "quotes": {"supplier": "ACME Lager GmbH", "issued": "vom 03.04.2026", "total": "Gesamt 1.487,50 EUR",
  "lines": [{"item": "Kugellager 6204", "amount": "1.250,00"}, {"item": "Versand"}, {"item": "Rundung", "amount": "Rundung 0,50"}]}}"#;

#[test]
fn what_the_text_does_not_support_goes_to_review_or_fails_the_step_or_is_only_reported() {
    let model = Model::saying(&[SLIPS]);
    let record = go(&invoice(""), json!({ "text": PAGE }), &model);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let read = result(&record, "read");
    assert_eq!(
        read["unsupported"],
        json!([
            "supplier",
            "total",
            "lines[0].amount",
            "lines[1].amount",
            "lines[2].item",
            "lines[2].amount"
        ])
    );
    assert_eq!(read["needs_review"], true);
    // The amount a thousand times too small: its quote is on the page, and does not say 1.4875.
    assert_eq!(read["sources"]["total"]["found"], true);
    assert_eq!(read["sources"]["total"]["matches"], false);
    // A blank amount the model filled in; a row made up to fit the gap.
    assert_eq!(
        read["sources"]["lines"][1]["amount"]["why"],
        "the model gave no quote for it"
    );
    assert_eq!(
        read["sources"]["lines"][2]["amount"]["why"],
        "its quote is not in the text"
    );
    assert_eq!(result(&record, "after")["review"], true);

    // keep: reported only.
    let record = go(
        &invoice("      unsupported: keep\n"),
        json!({ "text": PAGE }),
        &Model::saying(&[SLIPS]),
    );
    let read = result(&record, "read");
    assert_eq!(read["needs_review"], false);
    assert_eq!(read["unsupported"].as_array().unwrap().len(), 6);

    // fail: the step fails, and on_error takes it from there.
    let record = go(
        &invoice("      unsupported: fail\n"),
        json!({ "text": PAGE }),
        &Model::saying(&[SLIPS]),
    );
    match &record.outcome {
        Outcome::Failed { error, .. } => {
            assert!(
                error.contains("not supported by the text: supplier, total, lines[0].amount"),
                "{error}"
            );
        }
        other => panic!("{other:?}"),
    }
    let carried = invoice("      unsupported: fail\n")
        .replace("  - name: after", "    on_error: continue\n  - name: after");
    let record = go(&carried, json!({ "text": PAGE }), &Model::saying(&[SLIPS]));
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let failed = result(&record, "after")["failed"].to_string();
    assert!(failed.contains("not supported by the text"), "{failed}");
}

#[test]
fn fields_take_sources_too_with_derived_ones_and_those_read_as_written() {
    let workflow = r#"
name: Invoice
steps:
  - name: read
    extract:
      credential: model
      text: "{{ value.text }}"
      sources: true
      fields:
        - supplier
        - { name: total, type: number, as_written: true }
        - { name: tax, type: number, derived: true }
        - { name: due, type: date }
        - { name: paid, type: boolean }
"#;
    // The model copies the total as printed; the step reads it, then holds it to its quote. No quotes at all for
    // the last two: a model that leaves them out is not refused, its values are named.
    let model = Model::saying(&[
        r#"{"values": {"supplier": "ACME Lager GmbH", "total": "1.487,50", "tax": 237.5, "due": "2026-04-25", "paid": false, "extra": 1},
            "quotes": {"supplier": "ACME Lager GmbH", "total": "Gesamt 1.487,50 EUR", "due": "zahlbar bis 25. April 2026"}}"#,
    ]);
    let record = go(workflow, json!({ "text": PAGE }), &model);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let read = result(&record, "read");
    assert_eq!(
        read["json"],
        json!({ "supplier": "ACME Lager GmbH", "total": 1487.5, "tax": 237.5, "due": "2026-04-25", "paid": false })
    );
    assert_eq!(read["raw"], json!({ "total": "1.487,50" }));
    assert_eq!(read["calculated"], json!(["tax"]));
    assert_eq!(read["unsupported"], json!(["paid"]));
    assert_eq!(read["sources"]["due"]["matches"], true);
    assert_eq!(read["sources"]["total"]["matches"], true);
    assert_eq!(model.sent().len(), 1, "not asked again");
}

#[test]
fn a_pdf_s_own_text_is_what_quotes_are_looked_for_in_and_a_picture_has_none() {
    let pdf = r##"
name: From a PDF
format: 2
steps:
  - name: file
    convert: { format: pdf, name: invoice.pdf, text: "{{ value.text }}" }
  - name: read
    extract:
      credential: model
      files: "{{ steps.file }}"
      sources: true
      fields: [supplier, { name: total, type: number }]
"##;
    let said = r#"{"values": {"supplier": "ACME Lager GmbH", "total": 1487.5},
                   "quotes": {"supplier": "ACME Lager GmbH", "total": "Total due: 9.999,00"}}"#;
    let record = go(
        pdf,
        json!({ "text": "ACME Lager GmbH\n\nInvoice R-417\n\nTotal due: 1.487,50 EUR" }),
        &Model::saying(&[said]),
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let read = result(&record, "read");
    assert_eq!(read["sources"]["supplier"]["found"], true, "{read}");
    assert_eq!(read["sources"]["total"]["found"], false, "{read}");
    assert_eq!(read["unsupported"], json!(["total"]));
    assert!(read.get("sources_note").is_none());

    // A picture has no text to look in: found is not known, and that is said.
    let picture = r##"
name: From a picture
steps:
  - name: file
    convert: { format: base64, base64: '"AQID"', name: receipt.jpg, type: image/jpeg }
  - name: read
    extract:
      credential: model
      files: "{{ steps.file }}"
      sources: true
      fields: [supplier, { name: total, type: number }]
"##;
    let said = r#"{"values": {"supplier": "ACME Lager GmbH", "total": 1487.5},
                   "quotes": {"supplier": "ACME Lager GmbH", "total": "Total 1,487.50"}}"#;
    let record = go(picture, json!({}), &Model::saying(&[said]));
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let read = result(&record, "read");
    assert_eq!(read["sources"]["total"]["found"], Json::Null);
    assert_eq!(read["sources"]["total"]["matches"], true);
    assert_eq!(read["unsupported"], json!([]));
    assert!(
        read["sources_note"]
            .as_str()
            .unwrap()
            .contains("no text to check against")
    );
    // ... unless the picture's text, read elsewhere, is given beside it.
    let with_text = picture.replace(
        "      sources: true",
        "      sources: true\n      text: \"{{ value.ocr }}\"",
    );
    let record = go(
        &with_text,
        json!({ "ocr": "ACME Lager GmbH\nTotal 1,487.50" }),
        &Model::saying(&[said]),
    );
    let read = result(&record, "read");
    assert_eq!(read["sources"]["total"]["found"], true);
    assert_eq!(read["sources"]["total"]["line"], 2);
}

#[test]
fn an_ai_step_with_a_schema_takes_sources_and_mistakes_are_found_when_the_workflow_is_read() {
    let workflow = r#"
name: Ask
steps:
  - name: ask
    ai:
      credential: model
      prompt: "Who wrote this and when? {{ value.text }}"
      sources: true
      schema: { type: object, properties: { author: { type: string }, year: { type: integer } } }
"#;
    let model = Model::saying(&[
        r#"{"values": {"author": "Ada Marsh", "year": 1999}, "quotes": {"author": "by Ada Marsh", "year": "in 1989"}}"#,
    ]);
    let record = go(
        workflow,
        json!({ "text": "A note by Ada Marsh, written in 1989." }),
        &model,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let ask = result(&record, "ask");
    assert_eq!(ask["json"], json!({ "author": "Ada Marsh", "year": 1999 }));
    assert_eq!(ask["unsupported"], json!(["year"]));
    assert_eq!(ask["sources"]["author"]["found"], true);
    assert_eq!(ask["needs_review"], true);
    // A test run asks no model and shows the fields, as without sources.
    let shown = result(&go(workflow, json!({ "text": "x" }), &DryRun::default()), "ask");
    assert_eq!(shown["json"], json!({ "author": null, "year": null }));
    for (step, says) in [
        (
            "extract: { credential: m, text: hi, fields: [a], sources: yes please }",
            "extract.sources: true or false",
        ),
        (
            "extract: { credential: m, text: hi, fields: [a], sources: true, unsupported: shrug }",
            "extract.unsupported: review, fail or keep",
        ),
        (
            "extract: { credential: m, text: hi, fields: [a], unsupported: fail }",
            "extract.unsupported: with sources: true",
        ),
        (
            "extract: { credential: m, text: hi, fields: [{ name: a, derived: 1 }] }",
            "derived: true or false",
        ),
    ] {
        let e = Workflow::parse(&format!("name: x\nsteps:\n  - name: s\n    {step}\n")).unwrap_err();
        assert!(e.contains(says), "{step}: {e}");
    }
}
