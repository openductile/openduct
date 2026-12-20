// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Runs taken up again after `openduct start` was killed in the middle of them (SIGKILL) and started again on the same
//! data, for each way a run starts: it finishes once, and a call it had made before the kill is not made again - only
//! the call that was going when the program died is, with the same key. And a stop (SIGTERM) lets the step going
//! finish and hands the rest of the run to the next start, rather than cut a step off.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod restart;
mod studio;

use std::process::Command;
use std::time::Duration;

use restart::{Installation, Service, admin, ended, hook, kill, make, runs, until};
use serde_json::{Value, json};
use studio::{JSON, OPENDUCT, http};

/// Three calls named after `name`: one made before the kill, one going when it comes (held a while), one after.
fn three_calls(service: &Service, name: &str) -> Vec<Value> {
    vec![
        json!({ "name": "first", "http": { "method": "POST", "url": service.url(&format!("{name}-first")) } }),
        json!({ "name": "going", "http": { "method": "POST", "url": service.url(&format!("{name}-slow")) } }),
        json!({ "name": "last", "http": { "method": "POST", "url": service.url(&format!("{name}-last")) } }),
    ]
}

/// Each of `name`'s calls made once - the one going when the program was killed made again at most once, with the
/// same key.
fn made_once_each(service: &Service, name: &str) {
    let calls = service.calls();
    assert_eq!(service.count(&format!("{name}-first")), 1, "{calls:?}");
    assert_eq!(service.count(&format!("{name}-last")), 1, "{calls:?}");
    let keys = service.keys(&format!("{name}-slow"));
    assert!(!keys.is_empty() && keys.len() <= 2, "{keys:?}");
    assert!(
        keys.iter().all(|k| k.is_some() && *k == keys[0]),
        "one key: {keys:?}"
    );
}

/// Waits for the call to `slow`, kills the program, and starts it again: the studio's address.
fn kill_at(
    installation: &Installation,
    running: studio::Running,
    service: &Service,
    slow: &str,
) -> studio::Running {
    until(installation.data(), 90, &format!("the call to {slow}"), || {
        service.count(slow) > 0
    });
    kill(running);
    installation.start()
}

/// Waits for the workflow's one run to end, and says it ended well, once.
fn one_run_done(installation: &Installation, studio: &str, id: &str) {
    until(installation.data(), 120, "the run to end", || {
        !ended(studio, id).is_empty()
    });
    // Time for a second run, should one come.
    std::thread::sleep(Duration::from_secs(3));
    let runs = ended(studio, id);
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0].1, "done", "{:?}", restart::runs(studio, id));
}

#[test]
fn a_webhooks_run_killed_in_the_middle_goes_on_after_the_restart() {
    for keep in ["all", "none"] {
        let service = Service::start(Duration::from_secs(4));
        let installation = Installation::new(keep);
        let running = installation.start();
        let studio = running.studio.clone();
        let id = make(
            &studio,
            &json!({ "name": "Hooked", "trigger": { "webhook": {} }, "steps": three_calls(&service, "hook") }),
        );
        let sent = http(&studio, "POST", &hook(&studio, &id), &[JSON], Some(r#"{"n": 1}"#));
        assert_eq!(sent.status, 202, "{}", sent.body);
        let running = kill_at(&installation, running, &service, "hook-slow");
        one_run_done(&installation, &running.studio, &id);
        made_once_each(&service, "hook");
        kill(running);
    }
}

#[test]
fn a_run_its_caller_waits_for_goes_on_after_the_restart_and_answers_no_one() {
    let service = Service::start(Duration::from_secs(4));
    let installation = Installation::new("all");
    let running = installation.start();
    let studio = running.studio.clone();
    let mut steps = three_calls(&service, "sync");
    steps.push(json!({ "name": "answer", "respond": { "status": 200, "body": { "done": true } } }));
    let id = make(
        &studio,
        &json!({ "name": "Answers", "trigger": { "webhook": {} }, "steps": steps }),
    );
    let address = hook(&studio, &id);
    // The caller waits: the program is killed while it does - its connection closes, no answer.
    let caller = std::thread::spawn(move || http(&studio, "POST", &address, &[JSON], Some("{}")).status);
    let running = kill_at(&installation, running, &service, "sync-slow");
    assert!(
        caller.join().is_err(),
        "the caller is answered nothing: it was gone with the program"
    );
    one_run_done(&installation, &running.studio, &id);
    made_once_each(&service, "sync");
    let run = &runs(&running.studio, &id)[0];
    assert_eq!(run["steps"][3]["result"]["body"]["done"], true, "{run}");
    kill(running);
}

#[test]
fn a_stop_tells_a_caller_waiting_for_its_run_that_the_run_is_kept() {
    let service = Service::start(Duration::from_secs(4));
    let installation = Installation::new("all");
    let running = installation.start();
    let studio = running.studio.clone();
    let mut steps = three_calls(&service, "told");
    steps.push(json!({ "name": "answer", "respond": { "status": 200, "body": { "done": true } } }));
    let id = make(
        &studio,
        &json!({ "name": "Told", "trigger": { "webhook": {} }, "steps": steps }),
    );
    let address = hook(&studio, &id);
    let caller = std::thread::spawn(move || {
        let answer = http(&studio, "POST", &address, &[JSON], Some("{}"));
        (answer.status, answer.body)
    });
    until(installation.data(), 60, "the slow call", || {
        service.count("told-slow") == 1
    });
    restart::stop(running);
    // Told its run is kept, with its id - not cut off, as if the delivery were lost and to be sent again.
    let (status, body) = caller.join().unwrap();
    assert_eq!(status, 202, "{body}");
    assert!(body["run"].is_string(), "{body}");
    let running = installation.start();
    one_run_done(&installation, &running.studio, &id);
    for call in ["told-first", "told-slow", "told-last"] {
        assert_eq!(service.count(call), 1, "{:?}", service.calls());
    }
    kill(running);
}

#[test]
fn a_run_started_by_hand_or_by_a_topic_goes_on_after_the_restart() {
    let service = Service::start(Duration::from_secs(4));
    let installation = Installation::new("all");
    let running = installation.start();
    let studio = running.studio.clone();
    // By hand: the Run button of a live workflow, the API's run.
    let by_hand = make(
        &studio,
        &json!({ "name": "By hand", "trigger": "manual", "steps": three_calls(&service, "hand") }),
    );
    let sent = admin(
        &studio,
        "POST",
        &format!("/api/workflows/{by_hand}/run"),
        Some(&json!({ "input": { "n": 1 } })),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);
    let running = kill_at(&installation, running, &service, "hand-slow");
    one_run_done(&installation, &running.studio, &by_hand);
    made_once_each(&service, "hand");

    // By a topic's record.
    let studio = running.studio.clone();
    let session = admin(&studio, "GET", "/api/session", None);
    let workspace = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();
    let topic = format!("w.{workspace}.orders");
    let broker = running.broker.clone();
    let cli = |args: &[&str]| {
        let out = Command::new(OPENDUCT).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    cli(&["topic", "create", &topic, "--bootstrap", &broker]);
    let by_topic = make(
        &studio,
        &json!({ "name": "By topic", "trigger": { "topic": { "name": "orders", "start": "earliest" } },
                 "steps": three_calls(&service, "topic") }),
    );
    cli(&["send", &topic, r#"{"n": 1}"#, "--bootstrap", &broker]);
    let running = kill_at(&installation, running, &service, "topic-slow");
    one_run_done(&installation, &running.studio, &by_topic);
    made_once_each(&service, "topic");
    kill(running);
}

#[test]
fn a_scheduled_run_killed_in_the_middle_goes_on_after_the_restart() {
    let service = Service::start(Duration::from_secs(4));
    let installation = Installation::new("all");
    let running = installation.start();
    let studio = running.studio.clone();
    // Each time's calls named by its time.
    let steps: Vec<Value> = ["first", "slow", "last"]
        .iter()
        .map(|n| {
            json!({ "name": n, "http": { "method": "POST", "url": format!("{}/at-{{{{ trigger.slot }}}}-{n}", service.base) } })
        })
        .collect();
    let id = make(
        &studio,
        &json!({ "name": "Timed", "trigger": { "schedule": { "every": "30s" } }, "steps": steps }),
    );
    until(installation.data(), 90, "a scheduled run's slow call", || {
        service.calls().iter().any(|c| c.path.ends_with("-slow"))
    });
    let cut = service
        .calls()
        .iter()
        .find(|c| c.path.ends_with("-slow"))
        .map(|c| c.path.trim_end_matches("-slow").to_owned())
        .unwrap();
    kill(running);

    let running = installation.start();
    let studio = running.studio.clone();
    until(installation.data(), 120, "the cut time's last call", || {
        service.count(&format!("{cut}-last")) > 0
    });
    std::thread::sleep(Duration::from_secs(3));
    made_once_each(&service, &cut);
    let slot: i64 = cut.trim_start_matches("at-").parse().unwrap();
    let of_cut: Vec<Value> = runs(&studio, &id)
        .into_iter()
        .filter(|r| r["trigger"]["slot"].as_i64() == Some(slot))
        .collect();
    assert_eq!(of_cut.len(), 1, "{of_cut:?}");
    assert_eq!(of_cut[0]["status"], "done", "{of_cut:?}");
    kill(running);
}

#[test]
fn a_workflow_another_one_runs_goes_on_from_its_own_journal() {
    let service = Service::start(Duration::from_secs(4));
    let installation = Installation::new("none");
    let running = installation.start();
    let studio = running.studio.clone();
    let child = make(
        &studio,
        &json!({ "name": "Child", "trigger": "manual", "steps": three_calls(&service, "child") }),
    );
    let parent = make(
        &studio,
        &json!({ "name": "Parent", "trigger": { "webhook": {} }, "steps": [
            { "name": "call", "run_workflow": { "workflow": child } },
            { "name": "after", "http": { "method": "POST", "url": service.url("parent-after") } },
        ] }),
    );
    let sent = http(&studio, "POST", &hook(&studio, &parent), &[JSON], Some("{}"));
    assert_eq!(sent.status, 202, "{}", sent.body);
    let running = kill_at(&installation, running, &service, "child-slow");
    one_run_done(&installation, &running.studio, &parent);
    made_once_each(&service, "child");
    assert_eq!(service.count("parent-after"), 1, "{:?}", service.calls());
    kill(running);
}

/// The runs of `id` that wait.
fn waiting(studio: &str, id: &str) -> Vec<Value> {
    let answer = admin(studio, "GET", &format!("/api/workflows/{id}/waiting"), None);
    answer.body["waiting"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_run_going_on_from_its_answer_goes_on_after_the_restart() {
    let service = Service::start(Duration::from_secs(4));
    let installation = Installation::new("none");
    let running = installation.start();
    let studio = running.studio.clone();
    let session = admin(&studio, "GET", "/api/session", None);
    let workspace = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();
    let topic = format!("w.{workspace}.asks");
    let out = Command::new(OPENDUCT)
        .args(["topic", "create", &topic, "--bootstrap", &running.broker])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    // Started by a topic, it reads its answers apart from its records.
    let mut steps = vec![json!({ "name": "back", "wait": { "webhook": true, "timeout": "1h" } })];
    steps.extend(three_calls(&service, "answered"));
    let id = make(
        &studio,
        &json!({ "name": "Asks", "trigger": { "topic": { "name": "asks", "start": "earliest", "may_wait": true } }, "steps": steps }),
    );
    let out = Command::new(OPENDUCT)
        .args(["send", &topic, r#"{"n": 1}"#, "--bootstrap", &running.broker])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    until(installation.data(), 60, "the run to wait", || {
        waiting(&studio, &id).len() == 1
    });
    let url = waiting(&studio, &id)[0]["url"].as_str().unwrap().to_owned();
    let path = format!("/waits/{}", url.rsplit('/').next().unwrap());
    let called = http(&studio, "POST", &path, &[JSON], Some(r#"{"go": true}"#));
    assert_eq!(called.status, 200, "{}", called.body);
    let running = kill_at(&installation, running, &service, "answered-slow");
    until(installation.data(), 120, "the run to end", || {
        ended(&running.studio, &id).iter().any(|(_, s)| s == "done")
    });
    std::thread::sleep(Duration::from_secs(3));
    made_once_each(&service, "answered");
    kill(running);
}

#[test]
fn a_run_run_again_from_its_failed_step_goes_on_after_the_restart() {
    let service = Service::start(Duration::from_secs(4));
    let installation = Installation::new("all");
    let running = installation.start();
    let studio = running.studio.clone();
    let mut steps = three_calls(&service, "again");
    steps.insert(
        1,
        json!({ "name": "flaky", "http": { "method": "POST", "url": service.url("again-flaky") } }),
    );
    let id = make(
        &studio,
        &json!({ "name": "Again", "trigger": { "webhook": {} }, "steps": steps }),
    );
    let sent = http(&studio, "POST", &hook(&studio, &id), &[JSON], Some("{}"));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(installation.data(), 60, "the run to fail", || {
        ended(&studio, &id).iter().any(|(_, s)| s == "failed")
    });
    service.mend();
    let again = admin(
        &studio,
        "POST",
        &format!("/api/workflows/{id}/failed/run"),
        // The flaky call was a POST answered 500: it may have arrived, so running it again is confirmed
        // (writes are never repeated blindly).
        Some(&json!({ "confirm_may_send_twice": true })),
    );
    assert_eq!(again.status, 202, "{}", again.body);
    let running = kill_at(&installation, running, &service, "again-slow");
    until(installation.data(), 120, "the run again to end", || {
        ended(&running.studio, &id).iter().any(|(_, s)| s == "done")
    });
    std::thread::sleep(Duration::from_secs(3));
    made_once_each(&service, "again");
    assert_eq!(
        service.count("again-flaky"),
        2,
        "failed once, mended once: {:?}",
        service.calls()
    );
    kill(running);
}

#[test]
fn a_stop_lets_the_step_going_end_and_the_next_start_goes_on_from_the_step_after() {
    let service = Service::start(Duration::from_secs(4));
    let installation = Installation::new("none");
    let running = installation.start();
    let studio = running.studio.clone();
    // Longer than a stop waits: four slow calls.
    let steps: Vec<Value> = ["a", "b", "c", "d"]
        .iter()
        .map(|n| json!({ "name": n, "http": { "method": "POST", "url": service.url(&format!("stop-{n}-slow")) } }))
        .chain(std::iter::once(
            json!({ "name": "last", "http": { "method": "POST", "url": service.url("stop-last") } }),
        ))
        .collect();
    let id = make(
        &studio,
        &json!({ "name": "Stopped", "trigger": { "webhook": {} }, "steps": steps }),
    );
    let sent = http(&studio, "POST", &hook(&studio, &id), &[JSON], Some("{}"));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(installation.data(), 60, "the first slow call", || {
        service.count("stop-a-slow") == 1
    });
    let took = restart::stop(running);
    assert!(took < Duration::from_secs(9), "the stop took {took:?}");
    assert_eq!(service.count("stop-b-slow"), 0, "{:?}", service.calls());
    let running = installation.start();
    one_run_done(&installation, &running.studio, &id);
    for n in ["a", "b", "c", "d"] {
        assert_eq!(
            service.count(&format!("stop-{n}-slow")),
            1,
            "no step cut off: {:?}",
            service.calls()
        );
    }
    assert_eq!(service.count("stop-last"), 1);
    kill(running);
}
