// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::compare::{Verdict, compare};
use super::*;

/// A month's invoices read from a service, tallied in code, the team told; a failed read is routed.
const MONTH_END: &str = r#"
name: Month end
format: 2
sample: { month: "2026-11" }
goal:
  what: Every invoice of the month is paid in full
  measure: "{{ steps.tally.paid }}"
  of: "{{ steps.tally.invoices }}"
  target: at least 75%
steps:
  - name: invoices
    http:
      url: https://accounting.example.com/api/invoices
      sample: { invoices: [{ n: 1, open: 0 }, { n: 2, open: 0 }, { n: 3, open: 0 }, { n: 4, open: 5 }] }
    on_error: continue
  - name: down
    if:
      when: "{{ Not(IsBlank(steps.invoices.error)) }}"
      then:
        - name: stopped
          stop: { error: "the invoices could not be read" }
  - name: tally
    set:
      invoices: "{{ length(steps.invoices.body.invoices) }}"
      paid: "{{ length(filter(steps.invoices.body.invoices, i -> i.open = 0)) }}"
  - name: told
    http: { method: POST, url: https://chat.example.com/send, json: { text: '{{ steps.tally.paid & " paid" }}' } }
"#;

fn workflow(text: &str) -> Workflow {
    Workflow::parse(text).unwrap()
}

async fn ran(text: &str, case: &str) -> CaseRun {
    let w = workflow(text);
    let case = Case::parse("a-case", case).unwrap();
    check(&w.steps, std::slice::from_ref(&case)).unwrap();
    run_case(
        &w,
        &case,
        &DryRun::default(),
        Some(&json!({ "month": "2026-11" })),
    )
    .await
}

#[tokio::test]
async fn a_case_passes_when_its_run_ends_and_gives_what_is_expected() {
    let passed = ran(
        MONTH_END,
        "expect:\n  goal: met\n  steps:\n    tally: { paid: 3, invoices: 4 }\n",
    )
    .await;
    assert!(passed.passed, "{:?}", passed.differed);
    assert_eq!(
        passed.goal.as_ref().unwrap().says,
        "3 of 4 (75.0%) - target at least 75%: met"
    );
    // Just "finishes", and nothing at all, mean the run ends well.
    assert!(ran(MONTH_END, "expect: finishes\n").await.passed);
    assert!(ran(MONTH_END, "input: { month: \"2026-10\" }\n").await.passed);
}

#[tokio::test]
async fn what_differed_is_said_field_by_field() {
    let failed = ran(
        MONTH_END,
        "expect:\n  goal: missed\n  steps:\n    tally: { paid: 4, invoices: 4, late: 0 }\n    told: { status: 200 }\n",
    )
    .await;
    assert!(!failed.passed);
    assert_eq!(
        failed.differed,
        [
            "expected the goal missed, it was 3 of 4 (75.0%) - target at least 75%: met",
            "tally.paid: expected 4, got 3",
            "tally.late: expected 0, and it is not there",
            "told.status: expected 200, and it is not there",
        ]
    );
}

#[tokio::test]
async fn a_case_gives_a_steps_answer_or_makes_it_fail_and_the_workflow_goes_on_from_there() {
    // Another month: the service's answer is the case's, in place of the step's own sample.
    let poor = ran(
        MONTH_END,
        "answers:\n  invoices: { status: 200, body: { invoices: [{ n: 1, open: 9 }, { n: 2, open: 0 }] } }\nexpect:\n  goal: missed\n  steps:\n    tally: { paid: 1, invoices: 2 }\n",
    )
    .await;
    assert!(poor.passed, "{:?}", poor.differed);
    let step = &poor.run["steps"][0];
    assert_eq!(step["note"], "the case's answer: this step was not run");
    // The service is down: the workflow's own route for the failure is what the case proves.
    let down = ran(
        MONTH_END,
        "fails:\n  invoices: timed out after 30s\nexpect:\n  ends: failed\n  steps:\n    invoices: { error: timed out after 30s }\n",
    )
    .await;
    assert!(down.passed, "{:?}", down.differed);
    assert_eq!(down.run["at"], "stopped");
    assert!(down.goal.is_none(), "a run that did not end well is not measured");
    // Expecting it to end well says how it ended instead.
    let wrong = ran(MONTH_END, "fails:\n  invoices: timed out\n").await;
    assert_eq!(
        wrong.differed,
        ["expected the run to end done, it ended failed at stopped: the invoices could not be read"]
    );
}

#[tokio::test]
async fn checks_read_what_a_step_gave_and_an_ai_step_answered_by_a_case_takes_its_route() {
    let sorting = r#"
name: Sort
format: 2
steps:
  - name: kind
    classify:
      credential: model
      text: "{{ value.text }}"
      categories:
        - name: refund
          description: wants money back
          steps:
            - name: refunded
              set: { to: '{{ "finance" }}' }
        - name: question
          description: asks something
  - name: reply
    ai: { credential: model, prompt: "{{ value.text }}" }
"#;
    let case = r#"
input: { text: "money back please" }
answers:
  kind: { category: refund, categories: [refund] }
  reply: { text: "Your refund of 12.50 is on its way. {\"amount\": 12.5}" }
expect:
  steps:
    refunded: { to: finance }
checks:
  kind: { field: category, equals: refund }
  reply:
    - { contains: REFUND }
    - { pattern: "^Your refund" }
    - { field: amount, within: 0.01, of: 12.5 }
    - { field: amount, equals: 12.50 }
"#;
    let passed = ran(sorting, case).await;
    assert!(passed.passed, "{:?}", passed.differed);
    let failing = case
        .replace("contains: REFUND", "contains: exchange")
        .replace("within: 0.01, of: 12.5", "within: 0.01, of: 13")
        .replace("field: amount, equals: 12.50", "field: total, equals: 1")
        .replace("pattern: \"^Your refund\"", "equals: \"Done\"");
    let failed = ran(sorting, &failing).await;
    assert_eq!(
        failed.differed,
        [
            "reply: expected it to contain \"exchange\", got \"Your refund of 12.50 is on its way. {\\\"amount\\\": 12.5}\"",
            "reply: expected \"Done\", got \"Your refund of 12.50 is on its way. {\\\"amount\\\": 12.5}\"",
            "reply.amount: expected a number within 0.01 of 13, got 12.5",
            "reply.total: the answer has no such field",
        ]
    );
    // Without the case's answer the step gives its test-run stand-in: no model is asked.
    let stand_in = ran(
        sorting,
        "input: { text: hello }\nchecks:\n  reply: { contains: refund }\n",
    )
    .await;
    assert!(
        stand_in.differed[0].contains("(the model's answer, in a real run)"),
        "{:?}",
        stand_in.differed
    );
}

#[test]
fn a_case_reads_and_says_what_is_wrong() {
    for (wrong, said) in [
        ("expect: maybe", "expect: finishes, or what is expected"),
        ("expect: { ends: soon }", "expect.ends: done, skipped or failed"),
        (
            "expect: { goal: nearly }",
            "expect.goal: met, missed or not_measured",
        ),
        ("expect: { result: 1 }", "expect.result: not expected of a run"),
        ("fails: { a: 3 }", "fails.a: why the step fails"),
        (
            "fails: { a: { error: x, kind: lost } }",
            "kind not_sent, answered (with its status)",
        ),
        (
            "fails: { a: { error: x, kind: answered } }",
            "fails.a: why the step fails",
        ),
        ("fails: { a: { kind: not_sent } }", "fails.a: why the step fails"),
        (
            "fails: { a: { error: x, why: y } }",
            "fails.a: why the step fails",
        ),
        ("answer: { a: 3 }", "answer is not a setting of a case"),
        ("checks: { a: { starts: x } }", "starts is not part of a check"),
        (
            "checks: { a: { equals: x, contains: y } }",
            "a check is one of equals, contains, pattern",
        ),
        ("checks: { a: { pattern: \"(\" } }", "pattern:"),
        ("checks: { a: { within: 1 } }", "of: a number"),
    ] {
        let e = Case::parse("a-case", wrong).unwrap_err();
        assert!(e.contains(said), "{wrong}: {e}");
    }
    assert!(
        Case::parse("a case", "expect: finishes")
            .unwrap_err()
            .contains("a case's name")
    );
    // A case that names a step the workflow has not is refused with the workflow.
    let naming = Workflow::parse(
        "name: A\ncases:\n  - { name: one, answers: { fetch: {} } }\nsteps:\n  - name: a\n    set: { n: 1 }\n",
    );
    assert_eq!(
        naming.unwrap_err(),
        "case one: answers names the step fetch, and the workflow has no step called that"
    );
    let twice = Workflow::parse("name: A\ncases: [{ name: one }, { name: one }]\nsteps: []\n");
    assert!(twice.unwrap_err().contains("two cases are called one"));
    let carried = Workflow::parse(
        "name: A\ncases: [{ name: one, expect: finishes }]\nsteps:\n  - name: a\n    set: { n: 1 }\n",
    )
    .unwrap();
    assert_eq!(carried.runs.cases.len(), 1);
    assert!(
        Workflow::parse("name: A\nsteps: []\n")
            .unwrap()
            .runs
            .cases
            .is_empty()
    );
}

#[tokio::test]
async fn two_versions_are_compared_case_by_case_and_the_new_one_is_worse_when_any_case_is() {
    let old = workflow(MONTH_END);
    // The new version counts an invoice with anything open as paid when less than 10 is open: a changed rule.
    let new = workflow(&MONTH_END.replace("i.open = 0", "i.open < 10"));
    // And one that breaks the tally.
    let broken = workflow(&MONTH_END.replace("i.open = 0", "i.open > 100"));
    let cases = vec![
        Case::parse("a-month", "expect: { steps: { tally: { invoices: 4 } } }").unwrap(),
        Case::parse(
            "all-paid",
            "answers:\n  invoices: { body: { invoices: [{ open: 0 }] } }\nexpect: { goal: met }",
        )
        .unwrap(),
        Case::parse("down", "fails: { invoices: timed out }\nexpect: { ends: failed }").unwrap(),
    ];
    let sample = json!({ "month": "2026-11" });
    let on = |w: &Workflow| {
        let (w, cases, sample) = (w.clone(), cases.clone(), sample.clone());
        async move { run_all(&w, &cases, &DryRun::default(), Some(&sample)).await }
    };
    let (was, is, bad) = (on(&old).await, on(&new).await, on(&broken).await);
    assert!(was.iter().all(|r| r.passed), "{}", table(&was));
    let goals = |a: &Workflow, b: &Workflow| (a.runs.goal.clone().unwrap(), b.runs.goal.clone().unwrap());
    let (g_old, g_new) = goals(&old, &new);
    let better = compare(&was, &is, Some((&g_old, &g_new)));
    assert_eq!(better.verdict(), Verdict::Better);
    assert_eq!(better.cases[0].why, "the measure went from 75% to 100%");
    assert_eq!(
        better.says(),
        "The new version is better: 1 better, 2 the same, 0 worse of 3 cases."
    );
    let (g_old, g_bad) = goals(&old, &broken);
    let worse = compare(&was, &bad, Some((&g_old, &g_bad)));
    assert_eq!(worse.verdict(), Verdict::Worse);
    assert_eq!(
        worse.cases[1].why,
        "it passed before and fails now: expected the goal met, it was 0 of 1 (0.0%) - target at least 75%: missed"
    );
    assert!(
        worse.cases[0].why.starts_with("the goal was met before"),
        "{}",
        worse.table()
    );
    assert_eq!(worse.cases[2].verdict, Verdict::Same);
    assert_eq!(
        compare(&was, &was, Some((&g_old, &g_old))).verdict(),
        Verdict::Same
    );
    // The table a person reads.
    assert_eq!(
        table(&bad),
        "case      result  what differed\n\
         a-month   passed\n\
         all-paid  failed  expected the goal met, it was 0 of 1 (0.0%) - target at least 75%: missed\n\
         down      passed\n\
         2 of 3 cases passed.\n"
    );
}

/// A post to a channel that carries on when it fails, and stops the run when its post may have arrived.
const POST: &str = r#"
name: Post
format: 2
steps:
  - name: post
    on_error: continue
    http: { method: POST, url: https://social.example/posts, json: { text: hello } }
  - name: check
    if:
      when: '{{ steps.post.error_kind = "may_have_arrived" }}'
      then:
        - name: look
          stop: { error: "the post may be up: look before posting again" }
"#;

#[tokio::test]
async fn a_case_makes_a_step_fail_as_a_request_that_may_have_arrived_and_the_workflow_chooses_by_it() {
    let lost = ran(
        POST,
        "fails:\n  post: { error: no answer in time, kind: may_have_arrived }\nexpect:\n  ends: failed\n  steps:\n    post: { error_kind: may_have_arrived, may_send_twice: true }\n",
    )
    .await;
    assert!(lost.passed, "{:?}", lost.differed);
    assert_eq!(lost.run["at"], "look");
    assert_eq!(lost.run["steps"][0]["error_kind"], "may_have_arrived");
    // Answered with its status, or in words only: the workflow goes on.
    let busy = ran(
        POST,
        "fails:\n  post: { error: answered 503, kind: answered, status: 503 }\nexpect:\n  steps:\n    post: { error_kind: answered, error_status: 503 }\n",
    )
    .await;
    assert!(busy.passed, "{:?}", busy.differed);
    let plain = ran(
        POST,
        "fails:\n  post: refused\nexpect:\n  steps:\n    post: { error_kind: failed }\n",
    )
    .await;
    assert!(plain.passed, "{:?}", plain.differed);
}
