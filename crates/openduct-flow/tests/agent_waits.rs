// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent whose tool a person approves first, in a workflow's own runs, on a broker in memory: the call stops the
//! run, kept on the log with an approval's page; the node goes and another starts from the log; the person's yes
//! takes the run on from the same turn - the model is not asked that turn again - and the call is made; the turn's
//! next call stops it again, at a new address; a refusal (with the person's comment) and an approval nobody gives in
//! time each reach the model in the place of the call's result, and the call is not made. While it waits, where the
//! agent stood is kept as the model was shown it, its values sealed. The model is scripted from what it is sent; no
//! real model is asked.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openduct_broker::client::{ClientSecurity, EARLIEST, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::approval::Ask;
use openduct_flow::runner::{Topics, prepare, queue, serve};
use openduct_flow::waits::{Answered, Seal, TOPIC, Waits, keep_sweeping};
use openduct_flow::{Credential, Effects, HttpRequest, Workflow};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A model that, sent no tool results yet, refunds each of the run's orders (one turn, a call each), and once every
/// call has its result, says what came back; a shop that refunds; where the run's waits are kept.
struct Desk {
    waits: Arc<Waits>,
    /// Every request the model was sent, its body.
    asked: Mutex<Vec<Json>>,
    /// Every refund the shop made: its body.
    refunded: Mutex<Vec<Json>>,
    /// The approvals asked in the studio: none, where the run waits.
    studio: Mutex<Vec<Ask>>,
    /// Every message sent to the messenger: its address and body.
    messaged: Mutex<Vec<(String, Json)>>,
    /// The texts a guard's topics were judged on, in order.
    judged: Mutex<Vec<String>>,
}

impl Desk {
    /// What the model was last told of each tool call, in order.
    fn told(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        asked.last().map_or_else(Vec::new, |body| {
            body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["role"] == "tool")
                .map(|m| m["content"].as_str().unwrap().to_owned())
                .collect()
        })
    }
}

fn model_reply(body: &Json) -> Json {
    let messages = body["messages"].as_array().unwrap();
    let results: Vec<&str> = messages
        .iter()
        .filter(|m| m["role"] == "tool")
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    if results.is_empty() {
        let input = messages.iter().rfind(|m| m["role"] == "user").unwrap()["content"]
            .as_str()
            .unwrap();
        let calls: Vec<Json> = input
            .trim_start_matches("Refund ")
            .split(',')
            .enumerate()
            .map(|(i, order)| {
                json!({ "id": format!("c{}", i + 1), "type": "function", "function": {
                    "name": "refund", "arguments": json!({ "order": order.trim() }).to_string() } })
            })
            .collect();
        return json!({
            "model": "small-1",
            "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": calls } }],
            "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
        });
    }
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": format!("Done: {}", results.join(" | ")) } }],
        "usage": { "prompt_tokens": 60, "completion_tokens": 8 },
    })
}

impl Effects for Desk {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = serde_json::from_slice(&r.body.as_ref().unwrap().1).unwrap();
            // A guard's topics, judged: none of them.
            if r.url.ends_with("/chat/completions")
                && body["messages"][0]["content"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("Sort the text the user gives"))
            {
                let text = body["messages"][1]["content"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                self.judged.lock().unwrap().push(text);
                return Ok(Value::from_json(&json!({ "status": 200, "headers": {}, "body": {
                    "model": "small-1",
                    "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": "{\"categories\": [\"other\"]}" } }],
                    "usage": { "prompt_tokens": 20, "completion_tokens": 5 },
                } })));
            }
            if r.url.ends_with("/chat/completions") {
                let reply = model_reply(&body);
                self.asked.lock().unwrap().push(body);
                return Ok(Value::from_json(
                    &json!({ "status": 200, "headers": {}, "body": reply }),
                ));
            }
            if r.url.starts_with("https://api.telegram.org/") {
                self.messaged.lock().unwrap().push((r.url.clone(), body));
                return Ok(Value::from_json(
                    &json!({ "status": 200, "headers": {}, "body": { "ok": true, "result": { "message_id": 7 } } }),
                ));
            }
            assert!(r.url.ends_with("/refunds"), "{}", r.url);
            self.refunded.lock().unwrap().push(body);
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": { "refunded": true } }),
            ))
        })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name == "bot" {
            return Ok(Credential {
                kind: "telegram".to_owned(),
                fields: [("bot_token".to_owned(), "stand-in-token".to_owned())].into(),
            });
        }
        assert_eq!(name, "model");
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: [
                ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                ("api_key".to_owned(), "stand-in-key".to_owned()),
                ("model".to_owned(), "small-1".to_owned()),
            ]
            .into(),
        })
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }
    fn waits(&self) -> Option<Arc<Waits>> {
        Some(Arc::clone(&self.waits))
    }
    fn approve<'a>(&'a self, ask: Ask) -> Pending<'a> {
        Box::pin(async move {
            self.studio.lock().unwrap().push(ask);
            Err("asked in the studio".to_owned())
        })
    }
}

struct Node {
    stop: watch::Sender<bool>,
    runner: tokio::task::JoinHandle<Result<(), String>>,
    sweeper: tokio::task::JoinHandle<()>,
}

impl Node {
    async fn stop(self) {
        self.stop.send(true).unwrap();
        self.runner.await.unwrap().unwrap();
        self.sweeper.abort();
    }
}

/// Seals by turning the bytes around and writing them in hexadecimal, bound to the record's key.
#[derive(Debug)]
struct Backwards;

impl Seal for Backwards {
    fn seal(&self, bound: &str, plain: &[u8]) -> Result<String, String> {
        Ok(format!(
            "{bound}|{}",
            plain.iter().rev().map(|b| format!("{b:02x}")).collect::<String>()
        ))
    }
    fn open(&self, bound: &str, sealed: &str) -> Option<Vec<u8>> {
        let (b, hex) = sealed.split_once('|')?;
        if b != bound {
            return None;
        }
        let mut out: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
            .collect::<Option<_>>()?;
        out.reverse();
        Some(out)
    }
}

/// A node: its own memory of what waits (read from the log afresh), a runner of `workflow`, a sweeper.
async fn node(broker: &str, shared: &Arc<Shared>, workflow: &Arc<Workflow>) -> (Node, Arc<Waits>, Arc<Desk>) {
    node_sealing(broker, shared, workflow, None).await
}

/// The same, sealing with `seal` what waits.
async fn node_sealing(
    broker: &str,
    shared: &Arc<Shared>,
    workflow: &Arc<Workflow>,
    seal: Option<Arc<dyn Seal>>,
) -> (Node, Arc<Waits>, Arc<Desk>) {
    let waits = Arc::new(
        Waits::open_sealed(broker, "http://studio.test", seal)
            .await
            .unwrap(),
    );
    let desk = Arc::new(Desk {
        waits: Arc::clone(&waits),
        asked: Mutex::new(Vec::new()),
        refunded: Mutex::new(Vec::new()),
        studio: Mutex::new(Vec::new()),
        messaged: Mutex::new(Vec::new()),
        judged: Mutex::new(Vec::new()),
    });
    let (stop, stopped) = watch::channel(false);
    let runner = tokio::spawn(serve(
        Arc::clone(workflow),
        Arc::clone(shared),
        Arc::clone(&desk) as Arc<dyn Effects>,
        stopped.clone(),
    ));
    let sweeper = tokio::spawn(keep_sweeping(Arc::clone(&waits), stopped));
    (
        Node {
            stop,
            runner,
            sweeper,
        },
        waits,
        desk,
    )
}

async fn ready(definition: &str) -> (Broker, String, Arc<Shared>, Arc<Workflow>) {
    let broker = Broker::start(
        BrokerConfig::new("127.0.0.1:0".parse().unwrap()),
        Arc::new(MemoryStore::new()),
    )
    .await
    .unwrap();
    let addr = broker.local_addr().to_string();
    let shared = Arc::new(Shared::new(
        &addr,
        Duration::from_secs(10),
        &ClientSecurity::default(),
    ));
    let workflow = Arc::new(Workflow::parse(definition).unwrap());
    prepare(&mut shared.lend().await.unwrap(), &workflow.id)
        .await
        .unwrap();
    (broker, addr, shared, workflow)
}

async fn start_run(shared: &Shared, workflow: &Workflow, value: Json) -> String {
    let mut client = shared.lend().await.unwrap();
    queue(&mut client, &workflow.id, &value, &json!({ "trigger": "manual" }))
        .await
        .unwrap()
}

/// The workflow's history, oldest first.
async fn history(shared: &Shared, workflow: &Workflow) -> Vec<Json> {
    let topic = Topics::of(&workflow.id).runs;
    let mut client = shared.lend().await.unwrap();
    let fetched = client.fetch(&topic, &[(0, 0)], 0, 8 * 1024 * 1024).await.unwrap();
    let mut out = Vec::new();
    for answer in fetched {
        let mut batches = answer.batches;
        while !batches.is_empty() {
            let Ok(set) = kafka_protocol::records::RecordBatchDecoder::decode_with_custom_compression(
                &mut batches,
                Some(openduct_broker::client::records::decompress),
            ) else {
                break;
            };
            for r in set.records {
                if let Some(v) = r.value {
                    out.push(serde_json::from_slice(&v).unwrap());
                }
            }
        }
    }
    out
}

/// Every record of `topic` as written: its key and its value, as text.
async fn records(shared: &Shared, topic: &str) -> Vec<(String, String)> {
    let mut client = shared.lend().await.unwrap();
    let start = client.list_offset(topic, 0, EARLIEST).await.unwrap();
    let fetched = client
        .fetch(topic, &[(0, start)], 0, 8 * 1024 * 1024)
        .await
        .unwrap();
    let mut out = Vec::new();
    for answer in fetched {
        let mut batches = answer.batches;
        while !batches.is_empty() {
            let Ok(set) = kafka_protocol::records::RecordBatchDecoder::decode_with_custom_compression(
                &mut batches,
                Some(openduct_broker::client::records::decompress),
            ) else {
                break;
            };
            for r in set.records {
                let text = |b: Option<bytes::Bytes>| {
                    b.map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_default()
                };
                out.push((text(r.key), text(r.value)));
            }
        }
    }
    out
}

async fn until<F: Future<Output = bool>>(what: &str, mut done: impl FnMut() -> F) {
    tokio::time::timeout(Duration::from_secs(40), async {
        while !done().await {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

fn desk(approve: &str) -> String {
    format!(
        r#"
name: Refund desk
trigger: manual
steps:
  - name: desk
    agent:
      credential: model
      input: "Refund {{{{ value.orders }}}}"
      tools:
        - name: refund
          description: Refunds an order.
          parameters: {{ type: object, properties: {{ order: {{ type: string }} }}, required: [order] }}
          http: {{ method: POST, url: "https://shop.example.com/refunds", json: {{ order: "{{{{ args.order }}}}" }} }}
      approve: {approve}
  - name: after
    set: {{ said: "steps.desk.text" }}
"#
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_a_person_approves_first_stops_the_run_which_goes_on_from_the_same_turn_after_a_restart() {
    let definition = desk(r#"{ tools: [refund], title: "Refund for {{ value.customer }}?" }"#);
    let (broker, addr, shared, workflow) = ready(&definition).await;
    let (first, waits, desk) = node(&addr, &shared, &workflow).await;
    let run = start_run(
        &shared,
        &workflow,
        json!({ "orders": "A-1, A-2", "customer": "Mira" }),
    )
    .await;
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let asked = waits.waiting(&workflow.id).await.unwrap().remove(0);
    assert_eq!(
        (
            asked.run.as_str(),
            asked.step.as_str(),
            asked.kind.as_str(),
            asked.title.as_str()
        ),
        (run.as_str(), "desk", "approval", "Refund for Mira?")
    );
    // Its page says what would run.
    let (_, form) = waits.open_wait(&asked.token).await.unwrap().unwrap();
    let form = form.unwrap();
    assert!(
        form.description.contains("refund (http, on the web)"),
        "{}",
        form.description
    );
    assert!(
        form.description.contains(r#""order": "A-1""#),
        "{}",
        form.description
    );
    let kept = history(&shared, &workflow).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (&kept[0]["status"], &kept[0]["waiting"]["step"]),
        (&json!("waiting"), &json!("desk"))
    );
    assert!(
        kept[0]["waiting"].get("agent").is_none(),
        "where the agent stood is not in its history"
    );
    // Nothing was refunded, and nobody was asked in the studio.
    assert!(desk.refunded.lock().unwrap().is_empty());
    assert!(desk.studio.lock().unwrap().is_empty());
    assert_eq!(desk.asked.lock().unwrap().len(), 1);

    // The node goes; another starts from nothing but the log.
    first.stop().await;
    let (second, waits, desk) = node(&addr, &shared, &workflow).await;
    let yes =
        json!({ "approved": true, "decision": "approved", "comment": "", "answered_by": "ana@shop.example" });
    assert_eq!(
        waits.answer(&asked.token, "answer", &yes).await.unwrap(),
        Answered::Taken
    );
    // The turn's next call: the run stops again, at a new address.
    until("the next call to wait", || async {
        waits
            .waiting(&workflow.id)
            .await
            .unwrap()
            .iter()
            .any(|w| w.token != asked.token)
    })
    .await;
    let next = waits.waiting(&workflow.id).await.unwrap().remove(0);
    assert_eq!((next.run.as_str(), next.step.as_str()), (run.as_str(), "desk"));
    let (_, form) = waits.open_wait(&next.token).await.unwrap().unwrap();
    assert!(form.unwrap().description.contains(r#""order": "A-2""#));
    // The first call was made once the person said yes; the model was not asked its turn again.
    assert_eq!(*desk.refunded.lock().unwrap(), [json!({ "order": "A-1" })]);
    assert!(desk.asked.lock().unwrap().is_empty());

    let no = json!({ "approved": false, "decision": "rejected", "comment": "Already refunded.", "answered_by": "ana@shop.example" });
    assert_eq!(
        waits.answer(&next.token, "answer", &no).await.unwrap(),
        Answered::Taken
    );
    until("the run to end", || async {
        history(&shared, &workflow)
            .await
            .last()
            .is_some_and(|r| r["status"] == "done")
    })
    .await;
    let done = history(&shared, &workflow).await.pop().unwrap();
    assert_eq!(done["run"], run, "one run, from its start to its end");
    let agent = &done["steps"][0]["result"];
    assert_eq!(done["steps"][0]["name"], "desk");
    let calls = agent["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2, "{agent}");
    assert_eq!(
        calls[0]["approval"],
        json!({ "approved": true, "waited_ms": calls[0]["approval"]["waited_ms"], "answered_by": "ana@shop.example" })
    );
    assert!(calls[0].get("error").is_none(), "{}", calls[0]);
    assert_eq!(calls[1]["approval"]["approved"], false);
    assert_eq!(calls[1]["approval"]["comment"], "Already refunded.");
    // The model read the refusal, with the comment, in the place of the call's result.
    let told = desk.told();
    assert_eq!(told.len(), 2);
    assert!(told[0].contains("refunded"), "{told:?}");
    assert!(
        told[1].contains("a person refused this call: it was not run. They said: Already refunded."),
        "{told:?}"
    );
    assert_eq!(
        *desk.refunded.lock().unwrap(),
        [json!({ "order": "A-1" })],
        "A-2 is not refunded"
    );
    assert_eq!(desk.asked.lock().unwrap().len(), 1, "one more turn: the answer");
    assert_eq!(agent["metrics"]["tool_calls"], 2);
    assert_eq!(
        agent["usage"]["prompt_tokens"], 100,
        "both turns' tokens: {agent}"
    );
    assert!(agent["text"].as_str().unwrap().starts_with("Done: "));
    assert_eq!(done["steps"][1]["result"]["said"], agent["text"]);
    assert!(desk.studio.lock().unwrap().is_empty());
    second.stop().await;
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_nobody_approves_in_time_is_not_made_and_the_agent_goes_on_saying_so() {
    let (broker, addr, shared, workflow) = ready(&desk("{ tools: [refund], timeout: 1s }")).await;
    let (node, waits, desk) = node(&addr, &shared, &workflow).await;
    let run = start_run(&shared, &workflow, json!({ "orders": "A-9" })).await;
    until("the run to end", || async {
        history(&shared, &workflow)
            .await
            .last()
            .is_some_and(|r| r["status"] == "done")
    })
    .await;
    let done = history(&shared, &workflow).await.pop().unwrap();
    assert_eq!(done["run"], run);
    let call = &done["steps"][0]["result"]["calls"][0];
    assert_eq!(call["approval"]["timed_out"], true, "{call}");
    assert_eq!(call["approval"]["approved"], false);
    assert_eq!(
        call["error"],
        "nobody approved this call in the time it waited: it was not run"
    );
    assert!(desk.refunded.lock().unwrap().is_empty());
    assert!(desk.studio.lock().unwrap().is_empty());
    assert!(waits.waiting(&workflow.id).await.unwrap().is_empty());
    node.stop().await;
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_asked_in_a_messenger_too_sends_the_pages_buttons_but_not_the_calls_arguments() {
    let definition = desk(r#"{ tools: [refund], via: { app: telegram, credential: bot, to: '42' } }"#);
    let (_broker, addr, shared, workflow) = ready(&definition).await;
    let (node, waits, desk) = node(&addr, &shared, &workflow).await;
    start_run(&shared, &workflow, json!({ "orders": "A-1", "customer": "Mira" })).await;
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let asked = waits.waiting(&workflow.id).await.unwrap().remove(0);
    let messaged = desk.messaged.lock().unwrap().clone();
    assert_eq!(messaged.len(), 1, "one message for the one call");
    let (url, body) = &messaged[0];
    assert!(url.ends_with("/sendMessage"), "{url}");
    assert_eq!(body["chat_id"], "42");
    let text = body["text"].as_str().unwrap();
    assert!(
        text.starts_with("Approve refund?")
            && text.contains("An AI agent asks to run refund (http, on the web)"),
        "{text}"
    );
    // The buttons open the call's page, each with its choice made.
    let sent = body.to_string();
    for choice in ["choice=approve", "choice=reject"] {
        assert!(sent.contains(&format!("{}?{choice}", asked.token)), "{sent}");
    }
    // The arguments are on the page only.
    assert!(!sent.contains("A-1"), "{sent}");
    let (_, form) = waits.open_wait(&asked.token).await.unwrap().unwrap();
    assert!(
        form.unwrap().description.contains(r#""order": "A-1""#),
        "the page shows them"
    );
    assert!(desk.refunded.lock().unwrap().is_empty());
    assert!(desk.studio.lock().unwrap().is_empty());
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_agent_is_kept_as_its_model_was_shown_it_and_the_approved_call_runs_with_the_real_values() {
    let (broker, addr, shared, workflow) = ready(&desk("[refund]")).await;
    let seal: Arc<dyn Seal> = Arc::new(Backwards);
    let (node, waits, desk) = node_sealing(&addr, &shared, &workflow, Some(Arc::clone(&seal))).await;
    // The model is sent "Refund [email 1]", and refunds what it was sent: the call is put back before it is asked.
    let run = start_run(&shared, &workflow, json!({ "orders": "mira@mail.example" })).await;
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let sent = desk.asked.lock().unwrap()[0].to_string();
    assert!(
        sent.contains("Refund [email 1]") && !sent.contains("mira@"),
        "{sent}"
    );
    // On the log: where the agent stood, masked; its values and its page, sealed.
    let kept = records(&shared, TOPIC).await;
    let (_, wait) = kept.iter().find(|(k, _)| k.starts_with("wait/")).unwrap();
    let wait: Json = serde_json::from_str(wait).unwrap();
    let agent = &wait["waiting"]["agent"];
    assert_eq!(agent["masked"], true, "{agent}");
    assert!(agent["masked_values"]["sealed"].is_string(), "{agent}");
    assert!(wait["waiting"]["form"]["sealed"].is_string(), "{wait}");
    assert!(agent["conversation"].to_string().contains("[email 1]"), "{agent}");
    assert!(
        !agent.to_string().contains("mira@") && !wait["waiting"].to_string().contains("mira@"),
        "{wait}"
    );
    // The person sees the call as it will run.
    let asked = waits.waiting(&workflow.id).await.unwrap().remove(0);
    let (_, form) = waits.open_wait(&asked.token).await.unwrap().unwrap();
    let form = form.unwrap();
    assert!(
        form.description.contains(r#""order": "mira@mail.example""#),
        "{}",
        form.description
    );
    let yes =
        json!({ "approved": true, "decision": "approved", "comment": "", "answered_by": "ana@shop.example" });
    assert_eq!(
        waits.answer(&asked.token, "answer", &yes).await.unwrap(),
        Answered::Taken
    );
    until("the run to end", || async {
        history(&shared, &workflow)
            .await
            .last()
            .is_some_and(|r| r["status"] == "done")
    })
    .await;
    // The approved call ran with the real value; the model is still sent it masked.
    assert_eq!(
        *desk.refunded.lock().unwrap(),
        [json!({ "order": "mira@mail.example" })]
    );
    let last = desk.asked.lock().unwrap().last().unwrap().to_string();
    assert!(!last.contains("mira@"), "{last}");
    let done = history(&shared, &workflow).await.pop().unwrap();
    assert_eq!(done["run"], run);
    node.stop().await;
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guarded_agent_s_input_is_judged_once_and_its_verdict_holds_when_the_run_goes_on() {
    let definition = desk("[refund]").replace(
        "      approve: [refund]",
        "      approve: [refund]\n      guard: { mask: personal, refuse: { topics: [legal advice] } }",
    );
    let (broker, addr, shared, workflow) = ready(&definition).await;
    let (node, waits, desk) = node(&addr, &shared, &workflow).await;
    start_run(&shared, &workflow, json!({ "orders": "A-1" })).await;
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    assert_eq!(
        *desk.judged.lock().unwrap(),
        ["Refund A-1"],
        "the input, judged before the model read it"
    );
    // Where the agent stood keeps the verdict: passed, what was found, never a value.
    let kept = records(&shared, TOPIC).await;
    let (_, wait) = kept.iter().find(|(k, _)| k.starts_with("wait/")).unwrap();
    let wait: Json = serde_json::from_str(wait).unwrap();
    assert_eq!(wait["waiting"]["agent"]["guard"]["passed"], true, "{wait}");
    let asked = waits.waiting(&workflow.id).await.unwrap().remove(0);
    let yes =
        json!({ "approved": true, "decision": "approved", "comment": "", "answered_by": "ana@shop.example" });
    assert_eq!(
        waits.answer(&asked.token, "answer", &yes).await.unwrap(),
        Answered::Taken
    );
    until("the run to end", || async {
        history(&shared, &workflow)
            .await
            .last()
            .is_some_and(|r| r["status"] == "done")
    })
    .await;
    // Going on, the input was not judged again: only the agent's answer was, before it was given.
    let judged = desk.judged.lock().unwrap().clone();
    assert_eq!(judged.len(), 2, "{judged:?}");
    assert!(judged[1].starts_with("Done: "), "{judged:?}");
    let done = history(&shared, &workflow).await.pop().unwrap();
    let step = done["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "desk")
        .unwrap();
    assert_eq!(step["result"]["guard"]["input"]["passed"], true, "{step}");
    assert_eq!(*desk.refunded.lock().unwrap(), [json!({ "order": "A-1" })]);
    node.stop().await;
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_planning_agent_s_calls_wait_for_their_yes_one_by_one_and_a_no_stops_the_plan() {
    let definition = desk("[refund]").replace("      approve:", "      plan: { replans: 0 }\n      approve:");
    let (broker, addr, shared, workflow) = ready(&definition).await;
    let (node, waits, desk) = node(&addr, &shared, &workflow).await;
    let run = start_run(&shared, &workflow, json!({ "orders": "A-1, A-2, A-3" })).await;
    until("the plan's first call to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let first = waits.waiting(&workflow.id).await.unwrap().remove(0);
    let yes =
        json!({ "approved": true, "decision": "approved", "comment": "", "answered_by": "ana@shop.example" });
    assert_eq!(
        waits.answer(&first.token, "answer", &yes).await.unwrap(),
        Answered::Taken
    );
    until("the plan's next call to wait", || async {
        waits
            .waiting(&workflow.id)
            .await
            .unwrap()
            .iter()
            .any(|w| w.token != first.token)
    })
    .await;
    let next = waits.waiting(&workflow.id).await.unwrap().remove(0);
    let no = json!({ "approved": false, "decision": "rejected", "comment": "Not this one.", "answered_by": "ana@shop.example" });
    assert_eq!(
        waits.answer(&next.token, "answer", &no).await.unwrap(),
        Answered::Taken
    );
    until("the run to end", || async {
        history(&shared, &workflow)
            .await
            .last()
            .is_some_and(|r| r["status"] == "failed")
    })
    .await;
    let failed = history(&shared, &workflow).await.pop().unwrap();
    assert_eq!(failed["run"], run);
    let error = failed["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("the plan's call of refund failed, and the agent may make no new plan"),
        "{failed}"
    );
    // The plan was made once; the first call ran after its yes, the second not after its no, the third not at all.
    assert_eq!(*desk.refunded.lock().unwrap(), [json!({ "order": "A-1" })]);
    assert_eq!(desk.asked.lock().unwrap().len(), 1);
    node.stop().await;
    broker.shutdown().await;
}
