// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent step run on recorded turns: no model is asked, and the loop, the tools and the limits run for real.

#![allow(clippy::unwrap_used)]

use serde_json::{Value as Json, json};

use super::*;

/// A shop's assistant: it may look an order up (an HTTP tool) and note a refund (a code-free tool).
fn workflow(more: &str) -> Workflow {
    Workflow::parse(&format!(
        r#"
name: Shop assistant
format: 2
sample: {{ message: "Where is order 1182?" }}
steps:
  - name: helper
    agent:
      credential: model
      instructions: You answer the shop's customers.
      input: "{{{{ value.message }}}}"
      tools:
        - name: order_status
          description: An order's status, by its id.
          parameters: {{ type: object, properties: {{ id: {{ type: string }} }}, required: [id] }}
          http:
            url: 'https://shop.example.com/api/orders/{{{{ args.id }}}}'
            sample: {{ id: "1182", status: sent, sent_on: Monday }}
        - name: refund
          description: Refunds an order.
          parameters: {{ type: object, properties: {{ id: {{ type: string }} }}, required: [id] }}
          http: {{ method: POST, url: 'https://shop.example.com/api/refunds', json: {{ id: "{{{{ args.id }}}}" }} }}
{more}
  - name: told
    set: {{ answer: "{{{{ steps.helper.text }}}}" }}
"#
    ))
    .unwrap()
}

async fn ran(more: &str, case: &str) -> (CaseRun, Json) {
    let w = workflow(more);
    let case = Case::parse("a-case", case).unwrap();
    check(&w.steps, std::slice::from_ref(&case)).unwrap();
    let run = run_case(
        &w,
        &case,
        &DryRun::default(),
        Some(&json!({ "message": "Where is order 1182?" })),
    )
    .await;
    let helper = result_of(&run.run, "helper").cloned().unwrap_or_default();
    (run, helper)
}

const LOOKED_UP: &str = r#"
turns:
  helper:
    - says: I will look it up.
      calls: [{ tool: order_status, args: { id: "1182" } }]
      tokens: { in: 240, out: 18 }
    - says: Order 1182 was sent on Monday.
      tokens: { in: 310, out: 12 }
"#;

#[tokio::test]
async fn the_agents_loop_and_tools_run_on_the_recorded_turns_and_no_model_is_asked() {
    let (run, helper) = ran("", &format!("{LOOKED_UP}expect:\n  steps:\n    told: {{ answer: Order 1182 was sent on Monday. }}\nchecks:\n  helper: {{ contains: Monday }}\n")).await;
    assert!(run.passed, "{:?}", run.differed);
    assert_eq!(helper["test"], "recorded turns: no model was asked");
    assert_eq!(helper["text"], "Order 1182 was sent on Monday.");
    // Two turns, the tokens the recording says, and the call as the loop made it - the tool run as a test run runs it.
    assert_eq!(helper["metrics"]["turns"], 2);
    assert_eq!(
        helper["usage"],
        json!({ "prompt_tokens": 550, "completion_tokens": 30, "total_tokens": 580 })
    );
    assert_eq!(helper["calls"][0]["tool"], "order_status");
    assert_eq!(helper["calls"][0]["arguments"], json!({ "id": "1182" }));
    assert_eq!(helper["calls"][0]["result"]["body"]["status"], "sent");
    assert_eq!(helper["turns"][0]["tool_calls"], json!(["order_status"]));
    // A tool's result given by the case, in place of the tool's own stand-in.
    let (_, helper) = ran(
        "",
        &format!("{LOOKED_UP}answers:\n  order_status: {{ status: lost }}\n"),
    )
    .await;
    assert_eq!(helper["calls"][0]["result"], json!({ "status": "lost" }));
    // Without recorded turns the step is as in any test run: its first request shown, nothing asked.
    let (run, helper) = ran("", "expect: finishes\n").await;
    assert!(run.passed);
    assert_eq!(helper["text"], "(the agent's answer, in a real run)");
}

#[tokio::test]
async fn a_recording_that_runs_out_or_asks_for_what_is_not_there_is_said_plainly() {
    // The last recorded turn calls a tool: the agent goes on, and the recording has no more.
    let short = "turns:\n  helper:\n    - calls: [{ tool: order_status, args: { id: \"1182\" } }]\n";
    let (run, _) = ran("", short).await;
    assert_eq!(
        run.differed,
        [
            "expected the run to end done, it ended failed at helper: the recording has no turn 2 for the agent helper: \
          it holds 1. The agent went on - after a tool's result, or to put an answer right - where the recording stops"
        ]
    );
    // A tool the agent does not have, and arguments its schema refuses: said to the model, as in a real run.
    let wrong = r#"
turns:
  helper:
    - calls: [{ tool: cancel_order, args: { id: "1182" } }, { tool: order_status, args: { number: 1182 } }]
    - says: I could not look it up.
"#;
    let (run, helper) = ran("", wrong).await;
    assert!(run.passed, "{:?}", run.differed);
    assert_eq!(
        helper["calls"][0]["error"],
        "there is no tool \"cancel_order\" you may use: the tools are order_status, refund"
    );
    assert!(
        helper["calls"][1]["error"]
            .as_str()
            .unwrap()
            .starts_with("the arguments do not match the tool's schema"),
        "{helper}"
    );
    // A tool that fails in the case fails for the agent, which is told.
    let failing = format!("{LOOKED_UP}fails:\n  order_status: the shop did not answer\n");
    let (_, helper) = ran("", &failing).await;
    assert_eq!(helper["calls"][0]["error"], "the shop did not answer");
}

#[tokio::test]
async fn the_agents_own_limits_and_allow_list_hold_on_recorded_turns() {
    // One turn allowed, two recorded: the step fails as it would with a model.
    let (run, _) = ran("      max_turns: 1", LOOKED_UP).await;
    assert!(
        run.differed[0].ends_with("the agent did not finish in 1 turns (max_turns)"),
        "{:?}",
        run.differed
    );
    // The recorded tokens count against the step's budget.
    let (run, _) = ran("      max_total_tokens: 200", LOOKED_UP).await;
    assert!(
        run.differed[0].ends_with("the agent used 258 tokens, its most is 200 (max_total_tokens)"),
        "{:?}",
        run.differed
    );
    // A tool not allowed is refused, though the recording calls it.
    let refunding = r#"
turns:
  helper:
    - calls: [{ tool: refund, args: { id: "1182" } }]
    - says: Done.
"#;
    let (run, helper) = ran("      allow: [order_status]", refunding).await;
    assert!(run.passed, "{:?}", run.differed);
    assert_eq!(
        helper["calls"][0]["error"],
        "there is no tool \"refund\" you may use: the tools are order_status"
    );
    // An answer that must be JSON is checked, and the turn that puts it right is the recording's next.
    let json_out = "      output: { schema: { type: object, properties: { status: { type: string } }, required: [status] } }";
    let repaired = r#"
turns:
  helper:
    - says: It was sent.
    - says: { status: sent }
"#;
    let (run, helper) = ran(json_out, repaired).await;
    assert!(run.passed, "{:?}", run.differed);
    assert_eq!(helper["json"], json!({ "status": "sent" }));
    assert_eq!(helper["metrics"]["turns"], 2);
    let (run, _) = ran(json_out, "turns:\n  helper:\n    - says: It was sent.\n").await;
    assert!(
        run.differed[0].contains("the recording has no turn 2"),
        "{:?}",
        run.differed
    );
}

#[tokio::test]
async fn a_step_carries_its_own_recorded_turns_for_a_plain_test_run() {
    let sample = r#"      sample:
        - calls: [{ tool: order_status, args: { id: "1182" } }]
        - says: Order 1182 was sent on Monday."#;
    let w = workflow(sample);
    let event = Event {
        value: Value::from_json(&json!({ "message": "Where is order 1182?" })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    let record = crate::run::run(&w, &event, &DryRun::default()).await.to_json();
    assert_eq!(record["status"], "done", "{record}");
    assert_eq!(
        record["steps"][0]["result"]["text"],
        "Order 1182 was sent on Monday."
    );
    assert_eq!(
        record["steps"][0]["result"]["test"],
        "recorded turns: no model was asked"
    );
    assert_eq!(
        record["steps"][1]["result"]["answer"],
        "Order 1182 was sent on Monday."
    );
    // A case's turns for the step take the place of the step's own.
    let case = Case::parse("other", "turns:\n  helper:\n    - says: It is on its way.\n").unwrap();
    let run = run_case(&w, &case, &DryRun::default(), Some(&json!({ "message": "?" }))).await;
    assert_eq!(
        result_of(&run.run, "helper").unwrap()["text"],
        "It is on its way."
    );
    // What is wrong with a step's sample is said when the workflow is read.
    let wrong = Workflow::parse(
        "name: A\nsteps:\n  - name: helper\n    agent: { credential: model, input: hello, sample: [{}] }\n",
    );
    assert!(
        wrong
            .unwrap_err()
            .contains("agent.sample[0]: a turn says something, calls a tool, or both")
    );
}

#[tokio::test]
async fn the_whole_exchange_is_kept_where_run_data_is_kept_and_nothing_more_where_it_is_not() {
    // A tool's result far longer than the record's 2,000 characters, and a customer's address in the input.
    let long = "A".repeat(5_000);
    let case = format!(
        "input: {{ message: \"Where is order 1182? Write to ada@shop.example\" }}\nanswers:\n  order_status: {{ history: \"{long}\" }}\n{LOOKED_UP}"
    );
    crate::keep_values::on_this_thread(crate::keep_values::KeepValues::All);
    let (run, helper) = ran("", &case).await;
    assert!(run.passed, "{:?}", run.differed);
    // The record's own call is cut short, as before; the exchange holds the result whole.
    assert!(
        helper["calls"][0]["result"]
            .as_str()
            .unwrap()
            .contains("cut short"),
        "{}",
        helper["calls"][0]
    );
    let exchange = &helper["exchange"];
    assert_eq!(exchange["masked"], true);
    assert_eq!(exchange["limit_bytes"], 524_288);
    let messages = exchange["messages"].as_array().unwrap();
    let roles: Vec<&str> = messages.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user", "assistant", "tool", "assistant"]);
    assert!(
        messages[3]["content"].as_str().unwrap().contains(&long),
        "the tool's result, whole"
    );
    // The call with its whole arguments, as the model made it.
    assert!(messages[2].to_string().contains("order_status") && messages[2].to_string().contains("1182"));
    // Masked as a request to a model is: the address is a placeholder.
    assert!(!exchange.to_string().contains("ada@shop.example"), "{exchange}");
    assert!(messages[1]["content"].as_str().unwrap().contains("[email 1]"));

    // Keeping nothing: the record is as it always was, with no exchange.
    crate::keep_values::on_this_thread(crate::keep_values::KeepValues::None);
    let (run, helper) = ran("", &case).await;
    assert!(run.passed, "{:?}", run.differed);
    assert!(helper.get("exchange").is_none(), "{helper}");
    assert_eq!(helper["text"], "Order 1182 was sent on Monday.");
    crate::keep_values::on_this_thread(crate::keep_values::KeepValues::All);
}
