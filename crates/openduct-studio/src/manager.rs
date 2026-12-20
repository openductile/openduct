// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The runners: one kept going for every workflow that is on (its newest version), stopped when it is turned off,
//! changed or deleted, started again after a failure. Each runs with effects that open only its own workspace's
//! credentials and files, so a workflow of one client cannot use another's. The manager also keeps each workflow's
//! trigger record - its webhook's address, its schedule, its topic - so every trigger of a workspace can be listed.
//! A workflow with several triggers has each one's in its record, by name, and each one's tasks (its schedule, its
//! polls, its listening) going beside its runner.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use hyper::StatusCode;
use openduct_flow::runner;
use openduct_flow::{Trigger, Workflow};
use serde_json::{Value, json};
use tokio::sync::{Mutex, watch};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{NamedTriggerRecord, PRODUCTION, Role, SCHEMA, TriggerRecord, WorkflowRecord, now};
use crate::workflows::trigger_name;

type Task = tokio::task::JoinHandle<()>;

struct Running {
    /// The version it runs: a new one starts it again.
    hash: String,
    stop: watch::Sender<bool>,
    tasks: Vec<Task>,
}

/// Keeps a runner going for every workflow that is on, and stops those turned off, changed or deleted.
#[derive(Default)]
pub(crate) struct Manager {
    running: Mutex<HashMap<String, Running>>,
}

impl std::fmt::Debug for Manager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Manager").finish_non_exhaustive()
    }
}

/// The trigger record a workflow that is on has: of several triggers, the first's - and each one's, by name.
fn trigger_of(record: &WorkflowRecord, workflow: &Workflow, last_tick: Option<i64>) -> TriggerRecord {
    let (hook, every_ms, topic) = workflow.triggers.first().map_or((None, None, None), |t| {
        shown_of(record, &t.trigger, t.name.as_deref())
    });
    let several = workflow
        .triggers
        .iter()
        .filter_map(|t| {
            let name = t.name.clone()?;
            let (hook, every_ms, topic) = shown_of(record, &t.trigger, Some(&name));
            Some(NamedTriggerRecord {
                name,
                kind: t.trigger.kind().to_owned(),
                hook,
                every_ms,
                topic,
            })
        })
        .collect();
    TriggerRecord {
        schema: SCHEMA,
        workflow: record.id.clone(),
        workspace: record.workspace.clone(),
        kind: trigger_name(workflow).to_owned(),
        version: record.version,
        hook,
        every_ms,
        last_tick,
        topic,
        several,
        active: true,
        updated: now(),
    }
}

/// What a trigger record says of one trigger (called `name`, of several): its address, how often it runs, the topic
/// it reads.
fn shown_of(
    record: &WorkflowRecord,
    trigger: &Trigger,
    name: Option<&str>,
) -> (Option<String>, Option<u64>, Option<String>) {
    let address = |prefix: &str| match name {
        Some(name) => Some(format!("{prefix}{}/{name}", record.hook)),
        None => Some(format!("{prefix}{}", record.hook)),
    };
    match trigger {
        Trigger::Webhook { .. } => (address("/hooks/"), None, None),
        Trigger::Every(interval) => (None, u64::try_from(interval.every.as_millis()).ok(), None),
        Trigger::Calendar(_) => (None, None, None), // cron-schedules
        // Shown as its workspace writes it: `orders`, not the broker's `w.<workspace>.orders`.
        Trigger::Topic { name, .. } => (
            None,
            None,
            Some(
                name.strip_prefix(&openduct_flow::workspace_prefix(&record.workspace))
                    .unwrap_or(name)
                    .to_owned(),
            ),
        ),
        Trigger::Manual => (None, None, None),
        Trigger::Chat(_) => (Some(format!("/chat/{}", record.hook)), None, None), // chat trigger
        // forms-and-resume
        Trigger::Form(_) => (address("/forms/"), None, None),
        Trigger::Failed { workflow, .. } => (
            None,
            None,
            Some(openduct_flow::runner::Topics::of(workflow).failed),
        ),
        Trigger::FailedRuns => (None, None, None), // the failed runs other workflows send it
        // app triggers: how often a poll asks, or the address an app sends its deliveries to.
        Trigger::App(t) => match t.every {
            Some(every) => (None, u64::try_from(every.as_millis()).ok(), None),
            None => (address("/hooks/"), None, None),
        },
        Trigger::Rows(t) => (None, u64::try_from(t.every.as_millis()).ok(), None), // sql databases
        // storage: how often a folder is polled; a channel's messages come as they are published.
        Trigger::Storage(w) => (
            None,
            w.every().and_then(|e| u64::try_from(e.as_millis()).ok()),
            None,
        ),
        Trigger::Feed(t) => (None, u64::try_from(t.every().as_millis()).ok(), None), // web: how often a feed is asked
        Trigger::Mailbox(w) => (None, u64::try_from(w.every.as_millis()).ok(), None), // messaging
        Trigger::Devices(_) => (None, None, None), // devices: events come as they are sent
    }
}

impl Manager {
    pub(crate) async fn sync(&self, state: &State) {
        if let Err(e) = state.model.refresh().await {
            tracing::warn!(error = e, "cannot read the studio's records");
            return;
        }
        crate::policies::sync(state).await; // policies: before the workflows they may refuse
        crate::custom_apps::sync(state).await; // app generator: the custom apps, before the workflows that use them
        let mut wanted: HashMap<String, (WorkflowRecord, Workflow)> = HashMap::new();
        for (id, record) in state.model.workflows.all().await {
            if !record.active || record.deleted.is_some() {
                continue;
            }
            let definition = state
                .model
                .definition(&record.workspace, &record.hash)
                .await
                .unwrap_or(Value::Null);
            // Its steps' packages, on this node too (a workflow saved on another node of the cluster) - but not in a
            // restore's test copy, which fetches nothing from outside.
            if state.installation.test_copy().is_none() {
                crate::packages::ensure(state, &definition);
            }
            // app generator: read with the workspace's custom apps in reach.
            match crate::custom_apps::workflow(&record.workspace, &definition, Some(&id)) {
                // Keep nothing: a workflow that keeps values between its runs does not run, saying why.
                Ok(w) if let Err(e) = openduct_flow::keep_values::needs::check(&w) => {
                    tracing::warn!(workflow = id, error = e, "a workflow that is on cannot run");
                }
                Ok(mut w) => {
                    // A workflow reads its own workspace's topics, and watches only its own workspace's workflows.
                    if !own_workspace_only(state, &record, &mut w).await {
                        tracing::warn!(
                            workflow = id,
                            "it watches a workflow of another workspace, or none: it does not run"
                        );
                        continue;
                    }
                    // Its failed runs go only to a workflow of its own workspace.
                    if let Some(to) = w.runs.on_failure.clone()
                        && !state.model.workflows.get(&to).await.is_some_and(|other| {
                            other.workspace == record.workspace && other.deleted.is_none()
                        })
                    {
                        tracing::warn!(
                            workflow = id,
                            to,
                            "its on_failure names no workflow of its workspace"
                        );
                        w.runs.on_failure = None;
                    }
                    // So do its runs that missed their goal.
                    if let Some(goal) = w.runs.goal.as_mut()
                        && let Some(to) = goal.on_missed.clone()
                        && !state.model.workflows.get(&to).await.is_some_and(|other| {
                            other.workspace == record.workspace && other.deleted.is_none()
                        })
                    {
                        tracing::warn!(
                            workflow = id,
                            to,
                            "its goal's on_missed names no workflow of its workspace"
                        );
                        goal.on_missed = None;
                    }
                    wanted.insert(id, (record, w));
                }
                Err(e) => tracing::warn!(workflow = id, error = e, "a workflow that is on cannot run"),
            }
        }
        self.keep_triggers(state, &wanted).await;
        // A restore's test copy starts no runner: no schedule fires, nothing is polled, no topic's records and no
        // wait's answer start or resume a run. Its workflows stay on, as they were, for when it goes live.
        if state.installation.test_copy().is_some() {
            return;
        }
        let mut running = self.running.lock().await;
        let gone: Vec<String> = running
            .iter()
            .filter(|(id, r)| wanted.get(*id).is_none_or(|(w, _)| w.hash != r.hash))
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            if let Some(r) = running.remove(&id) {
                let _ = r.stop.send(true);
                // Its runs finish, it commits and leaves its group, while its new version (if any) starts: the new
                // one is given its partitions as soon as the old one has left, not when its session runs out.
                tokio::spawn(finish(r.tasks));
                tracing::info!(workflow = id, "workflow stopped");
            }
        }
        for (id, (record, workflow)) in wanted {
            if running.contains_key(&id) {
                continue;
            }
            // credential sharing: its runs act as who saved the version that runs.
            let by = crate::credential_sharing::acting(state, &record).await;
            let effects = match state.effects_as(&record.workspace, by.as_deref()) {
                Ok(e) => e,
                Err(e) => {
                    tracing::warn!(workflow = id, error = e, "cannot set up the workflow's effects");
                    continue;
                }
            };
            let (stop, stopping) = watch::channel(false);
            let workflow = Arc::new(workflow);
            // storage: a folder's polls are queued as a schedule's times are; a channel is listened to on one node.
            let storage = crate::storage::tasks(&id, &workflow, state, &effects, &stopping);
            let messaging = crate::messaging::tasks(&id, &workflow, state, &effects, &stopping); // messaging
            let devices = crate::devices::tasks(&id, &workflow, state, &effects, &stopping); // devices
            let mut tasks = vec![tokio::spawn(keep_running(
                Arc::clone(&workflow),
                Arc::clone(&state.shared),
                effects,
                stopping.clone(),
                state.installation.hold(),
            ))];
            tasks.extend(storage); // storage
            tasks.extend(messaging); // messaging
            tasks.extend(devices); // devices
            for named in &workflow.triggers {
                let name = named.name.clone();
                // A schedule's times, and the times of a poll (an app's, a feed's, a table's): queued by every node,
                // claimed once, and its runner polls at each.
                let every = match &named.trigger {
                    // Give or take: each time queued at its planned time, the same on every node.
                    Trigger::Every(interval) if !interval.spread.is_zero() => {
                        tasks.push(tokio::spawn(openduct_flow::calendar::every(
                            id.clone(),
                            name.clone(),
                            *interval,
                            Arc::clone(&state.shared),
                            stopping.clone(),
                        )));
                        None
                    }
                    Trigger::Every(interval) => Some(interval.every),
                    Trigger::App(t) => t.every,          // app triggers
                    Trigger::Feed(t) => Some(t.every()), // web
                    Trigger::Rows(t) => Some(t.every),   // sql databases
                    // cron-schedules: set times.
                    Trigger::Calendar(calendar) => {
                        tasks.push(tokio::spawn(openduct_flow::calendar::schedule(
                            id.clone(),
                            name.clone(),
                            calendar.clone(),
                            Arc::clone(&state.shared),
                            stopping.clone(),
                        )));
                        None
                    }
                    _ => None,
                };
                if let Some(every) = every {
                    tasks.push(tokio::spawn(keep_scheduling(
                        id.clone(),
                        name,
                        every,
                        Arc::clone(&state.shared),
                        stopping.clone(),
                    )));
                }
            }
            tracing::info!(workflow = id, "workflow running");
            running.insert(
                id,
                Running {
                    hash: record.hash,
                    stop,
                    tasks,
                },
            );
        }
    }

    /// Writes the trigger records that changed: one for each workflow that is on, off for the rest.
    async fn keep_triggers(&self, state: &State, wanted: &HashMap<String, (WorkflowRecord, Workflow)>) {
        let kept: HashMap<String, TriggerRecord> = state.model.triggers.all().await.into_iter().collect();
        for (id, (record, workflow)) in wanted {
            let last_tick = kept.get(id).and_then(|t| t.last_tick);
            let fresh = trigger_of(record, workflow, last_tick);
            let same = kept.get(id).is_some_and(|t| {
                t.active
                    && t.kind == fresh.kind
                    && t.version == fresh.version
                    && t.hook == fresh.hook
                    && t.every_ms == fresh.every_ms
                    && t.topic == fresh.topic
                    && t.several == fresh.several
            });
            if !same && let Err(e) = state.model.triggers.put(id, &fresh).await {
                tracing::warn!(workflow = id, error = e, "cannot keep the workflow's trigger");
            }
        }
        for (id, mut trigger) in kept {
            if trigger.active && !wanted.contains_key(&id) {
                trigger.active = false;
                trigger.updated = now();
                if let Err(e) = state.model.triggers.put(&id, &trigger).await {
                    tracing::warn!(workflow = id, error = e, "cannot keep the workflow's trigger");
                }
            }
        }
    }

    /// Every workflow told to stop at once, each given until one deadline to finish its runs and commit.
    pub(crate) async fn stop_all(&self) {
        let mut running = self.running.lock().await;
        let all: Vec<_> = running.drain().map(|(_, r)| r).collect();
        for r in &all {
            let _ = r.stop.send(true);
        }
        finish(all.into_iter().flat_map(|r| r.tasks).collect()).await;
    }
}

/// A workflow's topics made its own workspace's; and whether each workflow whose failures it watches is of its own
/// workspace - one that watches another's does not run.
async fn own_workspace_only(state: &State, record: &WorkflowRecord, workflow: &mut Workflow) -> bool {
    for named in &mut workflow.triggers {
        match &mut named.trigger {
            Trigger::Topic { name, .. } => *name = openduct_flow::workspace_topic(&record.workspace, name),
            Trigger::Failed { workflow: other, .. } => {
                let same = state
                    .model
                    .workflows
                    .get(other)
                    .await
                    .is_some_and(|other| other.workspace == record.workspace);
                if !same {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

/// How long a stopped workflow's tasks have to finish their runs, commit and leave, before they are cut off.
const FINISHING: Duration = Duration::from_secs(15);

/// Waits for a stopped workflow's tasks - told to stop already - to end, cutting off those still going at the end.
async fn finish(tasks: Vec<tokio::task::JoinHandle<()>>) {
    let until = tokio::time::Instant::now() + FINISHING;
    for task in tasks {
        let stopping = task.abort_handle();
        if tokio::time::timeout_at(until, task).await.is_err() {
            stopping.abort();
        }
    }
}

/// Every trigger of the workspace that is on: webhooks with their addresses, schedules, topics.
pub(crate) async fn triggers(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(e) = state.model.triggers.refresh().await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let workflows: HashMap<String, WorkflowRecord> = state.model.workflows.all().await.into_iter().collect();
    let out: Vec<Value> = state
        .model
        .triggers
        .all()
        .await
        .into_iter()
        .filter(|(_, t)| t.workspace == access.workspace.id && t.active)
        .flat_map(|(id, t)| {
            let name = workflows.get(&id).map(|w| w.name.clone());
            let one = json!({
                "workflow": id, "name": name, "kind": t.kind,
                "version": t.version, "hook": t.hook, "every_ms": t.every_ms, "topic": t.topic,
                "environment": PRODUCTION,
            });
            if t.several.is_empty() {
                return vec![one];
            }
            // Several triggers: each one, by its name.
            t.several
                .iter()
                .map(|n| {
                    json!({
                        "workflow": id, "name": name, "trigger": n.name, "kind": n.kind,
                        "version": t.version, "hook": n.hook, "every_ms": n.every_ms, "topic": n.topic,
                        "environment": PRODUCTION,
                    })
                })
                .collect()
        })
        .collect();
    json(StatusCode::OK, &json!({ "triggers": out }))
}

/// The runner, started again after a failure (the broker restarting, say), with a growing wait. While the
/// installation holds runs, nothing new starts (`hold`).
async fn keep_running(
    workflow: Arc<Workflow>,
    shared: Arc<openduct_broker::client::Shared>,
    effects: Arc<dyn openduct_flow::Effects>,
    stop: watch::Receiver<bool>,
    hold: runner::Hold,
) {
    let mut wait = Duration::from_secs(1);
    while !*stop.borrow() {
        match runner::serve_with_hold(
            Arc::clone(&workflow),
            Arc::clone(&shared),
            Arc::clone(&effects),
            stop.clone(),
            hold.clone(),
        )
        .await
        {
            Ok(()) => return,
            Err(e) => {
                tracing::warn!(
                    workflow = workflow.id,
                    error = e,
                    "the workflow's runner stopped: starting it again"
                );
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(60));
            }
        }
    }
}

/// The times of a workflow's trigger called `name` (none: its one trigger), every `every`, queued until `stop` says so.
pub(crate) async fn keep_scheduling(
    id: String,
    name: Option<String>,
    every: Duration,
    shared: Arc<openduct_broker::client::Shared>,
    stop: watch::Receiver<bool>,
) {
    while !*stop.borrow() {
        if let Err(e) =
            runner::schedule(id.clone(), name.clone(), every, Arc::clone(&shared), stop.clone()).await
        {
            tracing::warn!(
                workflow = id,
                error = e,
                "the workflow's schedule stopped: starting it again"
            );
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}
