// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A webhook's answer as it is written: what the step says handed on, and the answer as events and as text.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use http_body_util::BodyExt;
use serde_json::json;

use super::*;

/// A record of a run that ended `status`, its `answer` step having written `text`; a respond step's too, if given.
fn record(status: &str, text: &str, respond: Option<Value>) -> Value {
    let mut steps =
        vec![json!({ "name": "answer", "kind": "ai", "result": { "text": text }, "error": null })];
    if let Some(r) = respond {
        steps.push(json!({ "name": "reply", "kind": "respond", "result": r, "error": null }));
    }
    json!({ "status": status, "steps": steps })
}

fn said(text: &str, attempt: u32) -> Partial {
    Partial {
        attempt,
        text: text.to_owned(),
        said: Vec::new(),
    }
}

/// Every event of an answer, by name and data.
async fn read_events(answer: Streamed) -> Vec<(String, Value)> {
    let body = answer.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(body.to_vec())
        .unwrap()
        .split("\n\n")
        .filter_map(|e| {
            let name = e.lines().find_map(|l| l.strip_prefix("event: "))?;
            let data = e.lines().find_map(|l| l.strip_prefix("data: "))?;
            Some((name.to_owned(), serde_json::from_str(data).unwrap()))
        })
        .collect()
}

#[tokio::test]
async fn what_the_step_says_is_handed_on_then_how_the_run_ended() {
    let (tell, receiver) = watch::channel(Partial::default());
    let (record_in, record_out) = tokio::sync::oneshot::channel::<Option<Value>>();
    let (out, mut heard) = mpsc::channel(64);
    let follower = tokio::spawn(follow_from(
        Some(receiver),
        async move { record_out.await.ok().flatten() },
        out,
    ));
    // The step's first attempt starts: nothing to clear yet.
    tell.send(said("", 1)).unwrap();
    tell.send(said("Hel", 1)).unwrap();
    assert_eq!(heard.recv().await, Some(Heard::Text("Hel".to_owned())));
    tell.send(said("Hello", 1)).unwrap();
    assert_eq!(heard.recv().await, Some(Heard::Text("lo".to_owned())));
    // It starts again (an agent's next turn): cleared, then its new words.
    tell.send(said("Bye", 2)).unwrap();
    assert_eq!(heard.recv().await, Some(Heard::Reset));
    assert_eq!(heard.recv().await, Some(Heard::Text("Bye".to_owned())));
    let done = record("done", "Bye", None);
    record_in.send(Some(done.clone())).unwrap();
    assert_eq!(heard.recv().await, Some(Heard::Done(Some(done))));
    follower.await.unwrap();
    assert_eq!(heard.recv().await, None, "nothing after the end");
}

#[tokio::test]
async fn a_follower_with_no_listener_tells_only_the_end_and_stops_when_the_caller_goes() {
    let (out, mut heard) = mpsc::channel(4);
    follow_from(None, async { None }, out).await;
    assert_eq!(heard.recv().await, Some(Heard::Done(None)));
    // The caller gone: it stops, though the run is not done.
    let (out, heard) = mpsc::channel(4);
    drop(heard);
    follow_from(None, std::future::pending(), out).await;
}

#[tokio::test]
async fn events_give_each_piece_and_end_with_the_whole_answer() {
    let (send, heard) = mpsc::channel(16);
    for h in [
        Heard::Text("Your order ".to_owned()),
        Heard::Reset,
        Heard::Text("Order A-1 ".to_owned()),
        Heard::Done(Some(record(
            "done",
            "Order A-1 shipped.",
            Some(json!({ "status": 201, "body": { "ok": true } })),
        ))),
    ] {
        send.send(h).await.unwrap();
    }
    let answer = events("r-1".to_owned(), "answer".to_owned(), heard);
    assert_eq!(
        answer.headers()["content-type"],
        "text/event-stream; charset=utf-8"
    );
    assert_eq!(answer.headers()["x-openduct-run"], "r-1");
    let got = read_events(answer).await;
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["start", "text", "reset", "text", "text", "answer"]);
    assert_eq!(got[0].1, json!({ "run": "r-1" }));
    // What the record holds past what was told comes before the answer.
    assert_eq!(got[4].1, json!({ "text": "shipped." }));
    assert_eq!(
        got[5].1,
        json!({ "run": "r-1", "text": "Order A-1 shipped.", "status": 201, "body": { "ok": true } })
    );
}

#[tokio::test]
async fn events_end_with_an_error_or_the_run_going_on() {
    for (end, name, data) in [
        (
            Some(record("failed", "", None)),
            "error",
            json!({ "run": "r-2", "error": "the workflow failed" }),
        ),
        (None, "accepted", json!({ "run": "r-2" })),
    ] {
        let (send, heard) = mpsc::channel(4);
        send.send(Heard::Done(end)).await.unwrap();
        let got = read_events(events("r-2".to_owned(), "answer".to_owned(), heard)).await;
        assert_eq!(got.last().unwrap(), &(name.to_owned(), data));
    }
    // An answer told differently from what the record holds is told again, whole.
    let (send, heard) = mpsc::channel(4);
    send.send(Heard::Text("Maybe".to_owned())).await.unwrap();
    send.send(Heard::Done(Some(record("done", "Yes.", None))))
        .await
        .unwrap();
    let got = read_events(events("r-3".to_owned(), "answer".to_owned(), heard)).await;
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["start", "text", "reset", "text", "answer"]);
    assert_eq!(got[3].1["text"], "Yes.");
}

fn whole_said(said: &'static str) -> impl FnOnce(Option<Value>) -> std::future::Ready<Streamed> {
    move |_| {
        std::future::ready(
            Response::new(http_body_util::Full::new(Bytes::from_static(said.as_bytes()))).map(BodyExt::boxed),
        )
    }
}

#[tokio::test]
async fn text_comes_in_chunks_with_a_blank_line_for_each_start_again_and_its_outcome_last() {
    let (send, heard) = mpsc::channel(16);
    for h in [
        Heard::Text("Looking it up.".to_owned()),
        Heard::Reset,
        Heard::Text("Order A-1 ".to_owned()),
        Heard::Done(Some(record("done", "Order A-1 shipped.", None))),
    ] {
        send.send(h).await.unwrap();
    }
    let answer = text("r-4".to_owned(), "answer".to_owned(), heard, whole_said("whole")).await;
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(answer.headers()["content-type"], "text/plain; charset=utf-8");
    assert_eq!(answer.headers()["trailer"], OUTCOME);
    let body = answer.into_body().collect().await.unwrap();
    assert_eq!(body.trailers().unwrap()[OUTCOME], "done");
    assert_eq!(body.to_bytes(), "Looking it up.\n\nOrder A-1 shipped.");

    for (end, outcome) in [(Some(record("failed", "", None)), "failed"), (None, "accepted")] {
        let (send, heard) = mpsc::channel(4);
        send.send(Heard::Text("Half".to_owned())).await.unwrap();
        send.send(Heard::Done(end)).await.unwrap();
        let answer = text("r-5".to_owned(), "answer".to_owned(), heard, whole_said("whole")).await;
        let body = answer.into_body().collect().await.unwrap();
        assert_eq!(body.trailers().unwrap()[OUTCOME], outcome);
        assert_eq!(body.to_bytes(), "Half");
    }
}

#[tokio::test]
async fn a_run_that_ends_before_its_first_words_is_answered_as_without_streaming() {
    let (send, heard) = mpsc::channel(4);
    send.send(Heard::Reset).await.unwrap();
    send.send(Heard::Done(Some(record("done", "", None))))
        .await
        .unwrap();
    let answer = text("r-6".to_owned(), "answer".to_owned(), heard, whole_said("whole")).await;
    assert!(answer.headers().get("trailer").is_none());
    assert_eq!(answer.into_body().collect().await.unwrap().to_bytes(), "whole");
}

#[test]
fn the_step_s_text_is_read_from_the_run_s_record() {
    assert_eq!(text_of(&record("done", "Hi", None), "answer"), "Hi");
    let agent = json!({ "steps": [{ "name": "helper", "result": { "answer": "Done." } }] });
    assert_eq!(text_of(&agent, "helper"), "Done.");
    assert_eq!(text_of(&agent, "other"), "");
    assert_eq!(rest("Hello there", "Hello"), (false, " there"));
    assert_eq!(rest("Bye", "Hello"), (true, "Bye"));
}
