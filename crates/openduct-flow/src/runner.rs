// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow kept running: its events read from its topic as a consumer group (so the nodes of a cluster share
//! them), each run recorded in the workflow's history, an event whose run failed set aside with the reason - and the
//! group's position committed only once all that is stored, so a run is never lost: a crash repeats it instead.
//!
//! Each workflow has three topics of its own: `<id>.in` (what its webhook, schedule and Run button write), `<id>.runs`
//! (its history, kept 14 days) and `<id>.failed` (events set aside, kept until run again). A workflow started by a
//! topic reads that topic instead of `<id>.in`.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{
    ClientError, EARLIEST, Fetched, GroupState, Membership, Outgoing, Routed, Shared, records,
};
use openduct_expr::Value;
use serde_json::{Value as Json, json};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::MissedTickBehavior;

use crate::model::{Trigger, Workflow};
use crate::run::{Effects, Event, Outcome};

pub(crate) use keep::{Aside, keep};

mod feed_poll; // web
mod hold; // the installation's hold
mod keep; // a run kept in its history, a failed one set aside and sent on
mod messaging; // messaging
pub(crate) mod polling; // app triggers
mod resume;
mod rows; // sql databases
mod storage_poll; // storage

pub use hold::{Hold, skipped_words};
pub use polling::{carry_seen, hold_polls}; // a credential renamed: its triggers go on where they were

/// The prefix of every topic and group a workflow has.
pub const PREFIX: &str = "__openduct.flow.";
/// How long a workflow's history is kept unless its installation or the workflow says (see [`crate::runs::keep`]).
pub const HISTORY: Duration = crate::runs::keep::DEFAULT_FOR;
/// The partitions of a workflow's own topic: as many nodes as this can share its runs.
pub const PARTITIONS: i32 = 4;
const SESSION_MS: i32 = 30_000;
const HEARTBEAT: Duration = Duration::from_secs(3);

/// The names of a workflow's topics and group.
#[derive(Debug, Clone)]
pub struct Topics {
    pub input: String,
    pub runs: String,
    pub failed: String,
    pub group: String,
}

impl Topics {
    pub fn of(id: &str) -> Self {
        Self {
            input: format!("{PREFIX}{id}.in"),
            runs: format!("{PREFIX}{id}.runs"),
            failed: format!("{PREFIX}{id}.failed"),
            group: format!("{PREFIX}{id}"),
        }
    }

    /// The workflow's id.
    pub fn id(&self) -> &str {
        self.group.strip_prefix(PREFIX).unwrap_or(&self.group)
    }
}

/// An event as a workflow's own topic holds it.
pub fn envelope(value: &Json, details: &Json) -> Vec<u8> {
    json!({ "value": value, "details": details })
        .to_string()
        .into_bytes()
}

/// Makes the workflow's topics that are missing.
pub async fn prepare(client: &mut Routed, id: &str) -> Result<(), String> {
    let topics = Topics::of(id);
    let have: Vec<String> = client
        .topics()
        .await
        .map_err(|e| format!("cannot list topics: {e}"))?
        .into_iter()
        .map(|t| t.name)
        .collect();
    let history = crate::runs::keep::new_history_ms();
    for (name, partitions, retention) in [
        (&topics.input, PARTITIONS, None),
        (&topics.runs, 1, Some(history)),
        (&topics.failed, 1, None),
    ] {
        if have.contains(name) {
            continue;
        }
        match client.create_topic(name, partitions, retention).await {
            Ok(()) | Err(openduct_broker::client::ClientError::Refused { code: 36, .. }) => {}
            Err(e) => return Err(format!("cannot make the topic {name}: {e}")),
        }
    }
    Ok(())
}

/// Writes an event to the workflow's own topic, for a run (a webhook's delivery, a schedule's tick, the Run button):
/// the id its run will have.
pub async fn queue(client: &mut Routed, id: &str, value: &Json, details: &Json) -> Result<String, String> {
    let topics = Topics::of(id);
    let partitions = client
        .partition_count(&topics.input)
        .await
        .map_err(|e| format!("the workflow is not ready to run: {e}"))?;
    let turn = turn_for(now_ms(), partitions);
    let message = Outgoing {
        key: None,
        value: Some(Bytes::from(envelope(value, details))),
        headers: Vec::new(),
    };
    client
        .produce(&topics.input, turn, &[message], now_ms())
        .await
        .map(|offset| format!("{turn}-{offset}"))
        .map_err(|e| format!("cannot keep the event: {e}"))
}

/// The header a CatchErr record counts its hops in: how many "when a workflow fails" runs, each failing, led to it.
pub(crate) const HOPS: &str = "openduct-hops";

/// The most hops a failure takes: past it, a chain of workflows started by each other's failures stops.
const MAX_HOPS: u32 = 3;

fn hops_of(record: &kafka_protocol::records::Record) -> u32 {
    record
        .headers
        .iter()
        .find(|(k, _)| k.as_str() == HOPS)
        .and_then(|(_, v)| v.as_ref())
        .and_then(|v| std::str::from_utf8(v).ok()?.parse().ok())
        .unwrap_or(0)
}

/// The partition every scheduled run is queued to: each node of a cluster queues each one, and the one member of the
/// group that reads this partition runs each time once. It holds nothing else (`turn_for`), so the claim of a time -
/// its place committed before it runs (`Runner::claim`) - is never held back by a run of another kind before it.
pub(crate) const SCHEDULE_PARTITION: i32 = 0;

/// The partition a run of any other kind (a webhook's delivery, the Run button) is queued to: turn by turn over all but
/// the schedule's partition - over all of them only in a topic that has no other.
fn turn_for(now: i64, partitions: i32) -> i32 {
    let spread = i64::from(partitions.max(1));
    let turn = if spread > 1 {
        1 + now.rem_euclid(spread - 1)
    } else {
        0
    };
    i32::try_from(turn).unwrap_or(0)
}

/// How many records before a member's starting place it looks back through for the latest scheduled time claimed:
/// every node queues each time, and one that queued late puts an earlier time after a later one.
const CLAIM_WINDOW: i64 = 64;

/// Queues the scheduled run due at `due` (milliseconds since 1970).
pub(crate) async fn queue_scheduled(client: &mut Routed, id: &str, due: i64) -> Result<(), String> {
    let topics = Topics::of(id);
    let at = iso(due);
    let message = Outgoing {
        key: Some(Bytes::from(format!("schedule/{due}").into_bytes())),
        value: Some(Bytes::from(envelope(
            &json!({ "scheduled_at": at }),
            &json!({ "trigger": "schedule", "at": at, "slot": due }),
        ))),
        headers: Vec::new(),
    };
    client
        .produce(&topics.input, SCHEDULE_PARTITION, &[message], now_ms())
        .await
        .map(|_| ())
        .map_err(|e| format!("cannot keep the event: {e}"))
}

/// The latest scheduled time claimed in the schedule's partition before `next` - what the member that read it before
/// ran, or claimed to run - looking back over the last `CLAIM_WINDOW` records.
async fn slot_before(client: &mut Routed, topic: &str, next: &BTreeMap<i32, i64>) -> Option<i64> {
    let next = next.get(&SCHEDULE_PARTITION).copied().filter(|o| *o > 0)?;
    let earliest = client
        .list_offset(topic, SCHEDULE_PARTITION, EARLIEST)
        .await
        .unwrap_or(0);
    let from = (next - CLAIM_WINDOW).max(earliest).max(0);
    let fetched = client
        .fetch(topic, &[(SCHEDULE_PARTITION, from)], 0, 256 * 1024)
        .await
        .ok()?;
    let answer = fetched
        .into_iter()
        .find(|f| f.partition == SCHEDULE_PARTITION && f.error_code == 0)?;
    let mut batches = answer.batches;
    let mut latest = None;
    while !batches.is_empty() {
        let Ok(set) =
            RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
        else {
            break;
        };
        for record in set.records.iter().filter(|r| r.offset >= from && r.offset < next) {
            latest = latest.max(slot_of(&event_of(
                record,
                (topic, SCHEDULE_PARTITION, record.offset),
                true,
            )));
        }
    }
    latest
}

/// A record another workflow sent to CatchErr, as the run it starts sees it: its value as it came, and in its details
/// which workflow it failed in, at which run, and why.
fn failed_event(record: &kafka_protocol::records::Record, workflow: &str, event: Event) -> Event {
    let header = |name: &str| {
        record
            .headers
            .iter()
            .find(|(k, _)| k.as_str() == name)
            .and_then(|(_, v)| v.as_ref())
            .map(|v| String::from_utf8_lossy(v).into_owned())
    };
    let original: Json = serde_json::from_str(&event.details.to_json()).unwrap_or(Json::Null);
    Event {
        value: event.value,
        details: Value::from_json(&json!({
            "trigger": "failed",
            "workflow": workflow,
            "run": header("openduct-run"),
            "error": header("openduct-error"),
            "original": original,
        })),
    }
}

/// The time slot of a scheduled run, from its event's details.
fn slot_of(event: &Event) -> Option<i64> {
    let Value::Record(details) = &event.details else {
        return None;
    };
    details
        .get("slot")
        .and_then(|s| crate::template::as_text(s).parse::<i64>().ok())
}

/// Runs `workflow` until `stop` says so: up to its runs at once, each record's run kept in its history (and set aside
/// to CatchErr when it failed) before its place is committed - so a run is never lost, a crash repeating it instead.
/// Records with the same key in a partition run one after another, in order; others at once.
pub async fn serve(
    workflow: Arc<Workflow>,
    shared: Arc<Shared>,
    effects: Arc<dyn Effects>,
    stop: watch::Receiver<bool>,
) -> Result<(), String> {
    serve_with_hold(workflow, shared, effects, stop, Hold::never()).await
}

/// [`serve`], with the installation's hold: while it is on, nothing new starts (runner/hold.rs).
pub async fn serve_with_hold(
    workflow: Arc<Workflow>,
    shared: Arc<Shared>,
    effects: Arc<dyn Effects>,
    stop: watch::Receiver<bool>,
    hold: Hold,
) -> Result<(), String> {
    // forms-and-resume: a workflow started by another topic, or by another workflow's failures, whose runs may wait
    // reads its own topic too - for the events that say a waiting run's answer is in, and nothing else.
    if answers_apart(&workflow) {
        let answers = Runner::start(
            Arc::clone(&workflow),
            Arc::clone(&shared),
            Arc::clone(&effects),
            hold.clone(),
            Reads::Answers,
        );
        let trigger = Runner::start(workflow, shared, effects, hold, Reads::Trigger);
        let (answers, trigger) = tokio::try_join!(answers, trigger)?;
        tokio::try_join!(serve_runner(answers, stop.clone()), serve_runner(trigger, stop))?;
        return Ok(());
    }
    let runner = Runner::start(workflow, shared, effects, hold, Reads::Trigger).await?;
    serve_runner(runner, stop).await
}

/// Whether a workflow reads the events that say its waiting runs' answers are in apart from what starts its runs: one
/// started by another topic, or by another workflow's failures, with steps that wait.
fn answers_apart(workflow: &Workflow) -> bool {
    matches!(workflow.trigger, Trigger::Topic { .. } | Trigger::Failed { .. })
        && !crate::waits::waiting_steps(workflow).is_empty()
}

/// What a runner reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reads {
    /// What starts the workflow's runs: its trigger's topic.
    Trigger,
    /// The workflow's own topic, for the events that say a waiting run's answer is in: everything else there passed.
    Answers,
}

/// One runner's reading, until `stop` says so.
async fn serve_runner(mut runner: Runner, mut stop: watch::Receiver<bool>) -> Result<(), String> {
    let mut hold = runner.hold.clone();
    let mut beat = tokio::time::interval(HEARTBEAT);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut tick = tokio::time::interval(COMMIT_EVERY);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut fetching: Fetching = Box::pin(std::future::pending());
    let mut is_fetching = false;
    loop {
        if *stop.borrow() {
            break;
        }
        runner.start_held();
        if !is_fetching && runner.wants_more() {
            let shared = Arc::clone(&runner.shared);
            let source = runner.source.clone();
            let from = runner.reading();
            fetching = Box::pin(async move { shared.fetch(&source, &from).await });
            is_fetching = true;
        }
        let rejoin = tokio::select! {
            fetched = &mut fetching, if is_fetching => {
                is_fetching = false;
                runner.take_in(fetched.map_err(|e| runner.fail(&e))?)?;
                runner.claim().await? == GroupState::Rebalancing
            }
            Some(done) = runner.running.join_next(), if !runner.running.is_empty() => {
                runner.finished(done)?;
                false
            }
            _ = tick.tick() => {
                let state = runner.commit().await?;
                runner.trim_journals().await;
                state == GroupState::Rebalancing
            }
            _ = beat.tick() => runner.heartbeat().await? == GroupState::Rebalancing,
            // Held or released: what is being read is for the partitions read before - asked again, of the ones read
            // now. A read waits until something comes, and the schedule's partition may stay empty for long.
            () = hold.changed() => {
                fetching = Box::pin(std::future::pending());
                is_fetching = false;
                false
            }
            _ = stop.changed() => break,
        };
        if rejoin {
            // What is being read is for the partitions held before.
            is_fetching = false;
            runner.rejoin().await?;
        }
    }
    drop(fetching);
    runner.launch_claimed();
    runner.drain(GRACE).await?;
    // How far it got, and leaving the group - briefly: a broker already gone does not hold up a stop.
    let _ = tokio::time::timeout(LAST_WORDS, async {
        let _ = runner.commit().await;
        if let Ok(mut client) = runner.shared.lend().await {
            let _ = client.leave_group(&runner.member).await;
        }
    })
    .await;
    Ok(())
}

/// How many runs a workflow has going at once on each node, when it does not say.
pub const RUNS_AT_ONCE: u32 = 10;
/// The most a workflow may have going at once on each node.
pub const MAX_RUNS_AT_ONCE: u32 = 50;
/// How often finished runs' places are committed: a crash repeats at most this long's runs. Each commit is a write
/// the store flushes to its device, so not more often.
const COMMIT_EVERY: Duration = Duration::from_secs(1);
/// How long a stopping runner, or one whose group is shared out again, lets its runs finish.
const GRACE: Duration = Duration::from_secs(10);
/// How long a stopping runner takes to commit and leave its group.
const LAST_WORDS: Duration = Duration::from_secs(3);

type Fetching = Pin<Box<dyn Future<Output = Result<Vec<Fetched>, ClientError>> + Send>>;

/// A record taken in, its run not started yet.
struct Item {
    partition: i32,
    offset: i64,
    key: Option<Bytes>,
    event: Event,
    original: Option<Bytes>,
    hops: u32,
    /// A scheduled time: committed (claimed) before it runs, so it runs at most once - a run cut short by a node's
    /// loss is not run again by the member that takes the partition over.
    claimed: bool,
    /// What it kept of its steps before it was cut short: its journal, found as the partition was taken up.
    found: Option<crate::journal::Found>,
    /// Run again from its failed step: the run it is (its requests' keys made from that run's id), and the steps
    /// that had ended, as the record carries them.
    again: Option<String>,
    given: Option<Bytes>,
}

/// A run finished: where its record was, its key, and whether its run was kept.
type Finished = (i32, i64, Option<Bytes>, Result<(), String>);

/// Where a runner is in each partition.
struct Progress {
    /// Where to read next.
    fetch_at: BTreeMap<i32, i64>,
    /// Records taken in whose runs have not finished.
    open: BTreeMap<i32, BTreeSet<i64>>,
    /// What was committed last.
    committed: BTreeMap<i32, i64>,
}

impl Progress {
    fn new(next: BTreeMap<i32, i64>) -> Self {
        Self {
            committed: next.clone(),
            fetch_at: next,
            open: BTreeMap::new(),
        }
    }

    /// What to commit: in each partition, the first record whose run has not finished (or the next to read).
    fn due(&self) -> Vec<(i32, i64)> {
        self.fetch_at
            .iter()
            .filter_map(|(p, at)| {
                let upto = self.open.get(p).and_then(|o| o.first().copied()).unwrap_or(*at);
                (self.committed.get(p) != Some(&upto)).then_some((*p, upto))
            })
            .collect()
    }
}

/// A workflow's runner on this node: its group membership, what it has read, and its runs going.
struct Runner {
    workflow: Arc<Workflow>,
    shared: Arc<Shared>,
    effects: Arc<dyn Effects>,
    topics: Arc<Topics>,
    /// The group whose members share its reading.
    group: String,
    reads: Reads,
    source: String,
    earliest: bool,
    enveloped: bool,
    failed_from: Option<String>,
    partitions: i32,
    member: Membership,
    at_once: usize,
    progress: Progress,
    /// The latest scheduled time run: the same time queued by another node is run once - also by a member that has
    /// just taken the partition over, which starts from the time its last reader ran.
    last_slot: Option<i64>,
    /// A scheduled time was taken in and its claim (the commit past it) is still to be made.
    to_claim: bool,
    held: VecDeque<Item>,
    running: JoinSet<Finished>,
    /// Keys (in a partition) with a run going: the next record with one waits for it.
    busy: HashSet<(i32, Bytes)>,
    /// Records past the committed place that already have their run (runner/resume.rs).
    done: HashSet<(i32, i64)>,
    /// Whether the installation holds new runs (runner/hold.rs).
    hold: Hold,
    /// How far its runs' journals may be taken away (journal/).
    floors: Arc<crate::journal::Floors>,
    /// The journals of the runs cut short, found as its partitions were taken up: each taken by its run.
    found: std::collections::HashMap<(i32, i64), crate::journal::Found>,
}

impl Runner {
    async fn start(
        workflow: Arc<Workflow>,
        shared: Arc<Shared>,
        effects: Arc<dyn Effects>,
        hold: Hold,
        reads: Reads,
    ) -> Result<Self, String> {
        let fail = |e: ClientError| format!("workflow {}: {e}", workflow.id);
        let topics = Topics::of(&workflow.id);
        let mut client = shared.lend().await.map_err(fail)?;
        prepare(&mut client, &workflow.id).await?;
        // How long its history keeps runs, as the workflow (or the installation) says.
        crate::runs::keep::retain(&mut client, &topics.runs, &workflow.runs.keep.keeping()).await;
        let (source, earliest, enveloped) = match &workflow.trigger {
            _ if reads == Reads::Answers => (topics.input.clone(), true, true),
            Trigger::Topic { name, earliest, .. } => (name.clone(), *earliest, false),
            // The other workflow's CatchErr, from what fails from now on (its topics made, should it never have run).
            Trigger::Failed { workflow: other, .. } => {
                prepare(&mut client, other).await?;
                (Topics::of(other).failed, false, true)
            }
            _ => (topics.input.clone(), true, true),
        };
        let failed_from = match &workflow.trigger {
            Trigger::Failed { workflow: other, .. } if reads == Reads::Trigger => Some(other.clone()),
            _ => None,
        };
        // Its own group: where it has read to is not the trigger's.
        let group = match reads {
            Reads::Trigger => topics.group.clone(),
            Reads::Answers => format!("{}.answers", topics.group),
        };
        let partitions = client.partition_count(&source).await.map_err(fail)?;
        // journal: where its runs keep their steps as they go (the trigger's runs: a reader of answers keeps none).
        if reads == Reads::Trigger {
            crate::journal::prepare(&mut client, &workflow.id, partitions).await?;
        }
        drop(client);
        let member = shared
            .lend_for_join()
            .await
            .map_err(fail)?
            .join_group(&group, &source, partitions, SESSION_MS, None)
            .await
            .map_err(fail)?;
        let at_once = usize::try_from(workflow.runs_at_once.clamp(1, MAX_RUNS_AT_ONCE)).unwrap_or(1);
        let mut runner = Self {
            workflow,
            shared,
            effects,
            topics: Arc::new(topics),
            group,
            reads,
            source,
            earliest,
            enveloped,
            failed_from,
            partitions,
            member,
            at_once,
            progress: Progress::new(BTreeMap::new()),
            last_slot: None,
            to_claim: false,
            held: VecDeque::new(),
            running: JoinSet::new(),
            busy: HashSet::new(),
            done: HashSet::new(),
            hold,
            floors: Arc::default(),
            found: std::collections::HashMap::new(),
        };
        runner.read_positions().await?;
        Ok(runner)
    }

    fn fail(&self, e: &ClientError) -> String {
        format!("workflow {}: {e}", self.workflow.id)
    }

    /// Where to read each of its partitions from, as the group last committed.
    async fn read_positions(&mut self) -> Result<(), String> {
        let mut client = self.shared.lend().await.map_err(|e| self.fail(&e))?;
        let next = resume::positions(
            &mut client,
            &self.group,
            &self.source,
            &self.member,
            self.earliest,
        )
        .await?;
        if self.enveloped {
            self.last_slot = self
                .last_slot
                .max(slot_before(&mut client, &self.source, &next).await);
        }
        // Its history keys runs by where their records are in the trigger's topic: not where the answers are. So do
        // the journals (journal/): a run going on from its answer keeps none - cut short, it goes on again from its
        // answer, the steps before its wait kept with the wait.
        if self.reads == Reads::Trigger {
            self.done = resume::already_run(&mut client, &self.topics.runs, &next).await;
            // journal: what the runs cut short had done, for each to take when it runs again.
            let seal = self.effects.waits().and_then(|w| w.seal());
            let (found, ends) = crate::journal::scan(
                &mut client,
                &crate::journal::topic_of(&self.workflow.id),
                &self.workflow.id,
                &next,
                &self.done,
                seal.as_ref(),
            )
            .await;
            self.floors.begin(ends);
            for (&(partition, offset), f) in &found {
                self.floors.needs(partition, offset, f.first);
            }
            self.found = found;
        }
        self.progress = Progress::new(next);
        Ok(())
    }

    /// Takes away what the journals of runs no longer going hold: up to the first record a run going needs.
    async fn trim_journals(&mut self) {
        if self.reads == Reads::Answers {
            return; // it keeps no journals
        }
        let due = self.floors.due();
        if due.is_empty() {
            return;
        }
        let topic = crate::journal::topic_of(&self.workflow.id);
        let Ok(mut client) = self.shared.lend().await else {
            return;
        };
        for (partition, at) in due {
            match client.delete_records_before(&topic, partition, at).await {
                Ok(_) => self.floors.trimmed(partition, at),
                Err(e) => tracing::debug!(error = %e, "a journal could not be trimmed yet"),
            }
        }
    }

    /// Whether to read more: it holds partitions, and few records wait to run.
    /// While runs are held, only the schedule's partition is read: its times start at once (to be skipped).
    fn wants_more(&self) -> bool {
        !self.reading().is_empty()
            && (self.held.len() < self.at_once || (self.hold.is_on() && self.partitions > 1))
    }

    /// The records read, each to run - those that are not run (a failure past its hops, a time already run) passed.
    fn take_in(&mut self, fetched: Vec<Fetched>) -> Result<(), String> {
        for answer in fetched {
            if answer.error_code != 0 {
                return Err(format!(
                    "workflow {}: partition {} of {} answered with error code {}",
                    self.workflow.id, answer.partition, self.source, answer.error_code
                ));
            }
            let from = self
                .progress
                .fetch_at
                .get(&answer.partition)
                .copied()
                .unwrap_or(0);
            let mut batches = answer.batches;
            while !batches.is_empty() {
                let Ok(set) = RecordBatchDecoder::decode_with_custom_compression(
                    &mut batches,
                    Some(records::decompress),
                ) else {
                    break;
                };
                for record in set.records {
                    if record.offset < from {
                        continue;
                    }
                    self.progress.fetch_at.insert(answer.partition, record.offset + 1);
                    if !record.control {
                        self.take(answer.partition, &record);
                    }
                }
            }
        }
        Ok(())
    }

    fn take(&mut self, partition: i32, record: &kafka_protocol::records::Record) {
        // app triggers: what a workflow's polls have seen is kept beside its events, not run.
        // Its run is already in the history (a runner died before its place was committed): passed by.
        if polling::is_seen(record) || self.done.remove(&(partition, record.offset)) {
            return;
        }
        let mut event = event_of(
            record,
            (self.source.as_str(), partition, record.offset),
            self.enveloped,
        );
        // Reading for answers: anything else on the workflow's own topic is not its to run.
        if self.reads == Reads::Answers && !crate::waits::is_resume(&event) {
            return;
        }
        let mut hops = 0;
        if let Some(other) = &self.failed_from {
            hops = hops_of(record) + 1;
            if hops > MAX_HOPS {
                return;
            }
            event = failed_event(record, other, event);
        }
        let mut claimed = false;
        if let Some(slot) = slot_of(&event).filter(|_| self.enveloped) {
            if self.last_slot.is_some_and(|last| slot <= last) {
                return;
            }
            self.last_slot = Some(slot);
            claimed = true;
            self.to_claim = true;
        }
        // A claimed time is not waited on before committing: its commit IS its claim, made before it runs.
        if !claimed {
            self.progress
                .open
                .entry(partition)
                .or_default()
                .insert(record.offset);
        }
        let header = |name: &str| {
            record
                .headers
                .iter()
                .find(|(k, _)| k.as_str() == name)
                .and_then(|(_, v)| v.clone())
        };
        let again = header(crate::journal::AGAIN)
            .map(|v| String::from_utf8_lossy(&v).into_owned())
            .filter(|run| run.len() <= 64);
        self.held.push_back(Item {
            partition,
            offset: record.offset,
            key: record.key.clone(),
            event,
            original: record.value.clone(),
            hops,
            claimed,
            found: self.found.remove(&(partition, record.offset)),
            given: again.as_ref().and_then(|_| header(crate::journal::STEPS)),
            again,
        });
    }

    /// Starts the records waiting, in order, while there is room: one whose key has a run going (or waiting before
    /// it) waits on.
    fn start_held(&mut self) {
        let mut blocked: HashSet<(i32, Bytes)> = HashSet::new();
        let mut kept = VecDeque::new();
        while let Some(item) = self.held.pop_front() {
            if self.running.len() >= self.at_once {
                kept.push_back(item);
                kept.extend(self.held.drain(..));
                break;
            }
            let lane = item.key.clone().map(|k| (item.partition, k));
            match lane {
                // While runs are held, it waits - and so does every record after it with its key.
                lane if !self.may_start(&item) => {
                    blocked.extend(lane);
                    kept.push_back(item);
                }
                Some(lane) if self.busy.contains(&lane) || blocked.contains(&lane) => {
                    blocked.insert(lane);
                    kept.push_back(item);
                }
                lane => {
                    if let Some(lane) = lane {
                        self.busy.insert(lane);
                    }
                    self.launch(item);
                }
            }
        }
        self.held = kept;
    }

    /// A claimed time's work that is not a run - a poll, a renewal - counted as going while it goes.
    fn work(&mut self, item: Item, job: impl Future<Output = ()> + Send + 'static) {
        self.running.spawn(async move {
            let _going = crate::usage::Going::poll();
            job.await;
            (item.partition, item.offset, item.key, Ok(()))
        });
    }

    fn launch(&mut self, item: Item) {
        // The installation's hold: a schedule's time is skipped, a poll's let go (runner/hold.rs).
        let (partition, offset) = (item.partition, item.offset);
        let Some(item) = self.held_back(item) else {
            self.floors.ended(partition, offset);
            return;
        };
        // sql databases: a claimed time of a workflow a table's rows start is a poll of the table, not a run.
        if item.claimed
            && let Some(job) = rows::tick(
                &self.workflow,
                &self.shared,
                &self.effects,
                &self.member,
                &self.topics,
                &item.event,
            )
        {
            return self.work(item, job);
        }
        // web: a claimed time of a workflow a feed's new items start is a poll of the feed, not a run.
        let Some(item) = feed_poll::launch(self, item) else {
            return;
        };
        // storage: a claimed time of a workflow a folder's poll starts is a poll, not a run.
        if item.claimed
            && storage_poll::polls(&self.workflow).is_some()
            && let Some(slot) = slot_of(&item.event)
        {
            let (shared, topics) = (Arc::clone(&self.shared), Arc::clone(&self.topics));
            let job = storage_poll::tick(
                Arc::clone(&self.workflow),
                shared,
                Arc::clone(&self.effects),
                self.member.clone(),
                topics,
                slot,
            );
            return self.work(item, job);
        }
        // app triggers: a claimed time of a workflow an app's poll starts is a poll, not a run.
        if item.claimed
            && polling::polls(&self.workflow).is_some()
            && let Some(slot) = slot_of(&item.event)
        {
            let (shared, topics) = (Arc::clone(&self.shared), Arc::clone(&self.topics));
            let job = polling::tick(
                Arc::clone(&self.workflow),
                shared,
                Arc::clone(&self.effects),
                self.member.clone(),
                topics,
                slot,
            );
            return self.work(item, job);
        }
        // messaging: a claimed time of a workflow a mailbox's poll starts is a poll; of an app webhook whose
        // registration runs out, a renewal - neither is a run.
        if item.claimed
            && let Some(job) = messaging::tick(
                &self.workflow,
                &self.shared,
                &self.effects,
                &self.member,
                &self.topics,
                &item.event,
            )
        {
            return self.work(item, job);
        }
        let workflow = Arc::clone(&self.workflow);
        let effects = Arc::clone(&self.effects);
        let shared = Arc::clone(&self.shared);
        let resume = self.resume_of(&item);
        // What the run uses is counted on its own task, and kept with it in its history (usage.rs).
        self.running.spawn(crate::usage::counted(async move {
            let _going = crate::usage::Going::run();
            crate::usage::received(item.original.as_ref().map_or(0, Bytes::len));
            // forms-and-resume: a workflow with steps that wait, and a run taken up again, are run by `waits`.
            if crate::waits::takes(&workflow, &item.event) {
                let taken = crate::waits::Taken {
                    id: format!("{}-{}", item.partition, item.offset),
                    event: &item.event,
                    original: item.original.as_ref(),
                    hops: item.hops,
                    resume,
                };
                let kept = crate::waits::launch(&workflow, &shared, effects.as_ref(), taken).await;
                return (item.partition, item.offset, item.key, kept);
            }
            let outcome = crate::run::run_resumed(&workflow, &item.event, effects.as_ref(), resume).await;
            crate::meters::run(
                match outcome.outcome {
                    Outcome::Done => crate::meters::Ended::Done,
                    Outcome::Skipped { .. } => crate::meters::Ended::Skipped,
                    // forms-and-resume: a run of a workflow without steps that wait never waits.
                    Outcome::Failed { .. } | Outcome::Waiting { .. } => crate::meters::Ended::Failed,
                },
                std::time::Duration::from_millis(outcome.ms),
            );
            let id = format!("{}-{}", item.partition, item.offset);
            let aside = Aside {
                original: item.original.as_ref(),
                hops: item.hops,
                again: item.again.as_deref(),
            };
            let kept = keep(&shared, &workflow, &id, &item.event, &outcome, aside).await;
            (item.partition, item.offset, item.key, kept)
        }));
    }

    fn finished(&mut self, done: Result<Finished, tokio::task::JoinError>) -> Result<(), String> {
        let (partition, offset, key, kept) =
            done.map_err(|e| format!("workflow {}: a run stopped unexpectedly: {e}", self.workflow.id))?;
        if let Some(open) = self.progress.open.get_mut(&partition) {
            open.remove(&offset);
        }
        // journal: a run kept in its history is done with its journal.
        if kept.is_ok() {
            self.floors.ended(partition, offset);
        }
        if let Some(key) = key {
            self.busy.remove(&(partition, key));
        }
        kept
    }

    /// What a run starts with besides its event: the steps it kept before it was cut short, or was given to run
    /// again from its failed step; where it writes its journal; what its requests' keys are made from.
    fn resume_of(&mut self, item: &Item) -> crate::journal::Resume {
        let run = format!("{}-{}", item.partition, item.offset);
        let seal = self.effects.waits().and_then(|w| w.seal());
        let found = item.found.as_ref();
        let given = item
            .given
            .as_deref()
            .and_then(|b| serde_json::from_slice::<Vec<Json>>(b).ok())
            .unwrap_or_default();
        // A reader of answers: its records' places are not the trigger's, so its runs keep no journal (it would be
        // keyed as a run of the trigger's is), and their requests' keys are made apart from those runs'.
        if self.reads == Reads::Answers {
            return crate::journal::Resume {
                chain: None,
                given,
                progress: None,
                key_base: format!("answer-{run}"),
            };
        }
        let progress = crate::journal::Progress::new(
            Arc::clone(&self.shared),
            &self.workflow.id,
            (item.partition, item.offset),
            found.map_or(0, |f| f.chain.entries.len()),
            Arc::clone(&self.floors),
            seal,
        );
        crate::journal::Resume {
            chain: found.map(|f| f.chain.clone()),
            given,
            progress: Some(Arc::new(progress)),
            key_base: item.again.clone().unwrap_or(run),
        }
    }

    /// Lets the runs going finish, for at most `within`; those still going then are stopped, to run again.
    async fn drain(&mut self, within: Duration) -> Result<(), String> {
        let until = tokio::time::Instant::now() + within;
        while !self.running.is_empty() {
            match tokio::time::timeout_at(until, self.running.join_next()).await {
                Ok(Some(done)) => self.finished(done)?,
                Ok(None) => break,
                Err(_) => {
                    self.running.abort_all();
                    while self.running.join_next().await.is_some() {}
                    break;
                }
            }
        }
        Ok(())
    }

    /// Claims the scheduled times just taken in, before any of them runs: their places are committed first, so a member
    /// that takes the partition over later starts past them and never runs one of those times again. A commit the
    /// group refuses (this member no longer holds the partition) is an error: nothing it took in runs here, and the
    /// member that holds the partition runs those times.
    async fn claim(&mut self) -> Result<GroupState, String> {
        if !std::mem::take(&mut self.to_claim) {
            return Ok(GroupState::Stable);
        }
        match self.commit().await {
            Ok(GroupState::Stable) => Ok(GroupState::Stable),
            // Refused: the times are not this member's - the member that holds the partition next runs them.
            Ok(state) => {
                self.held.retain(|item| !item.claimed);
                Ok(state)
            }
            Err(e) => {
                self.held.retain(|item| !item.claimed);
                Err(e)
            }
        }
    }

    /// Starts every claimed time still waiting, room or not: a time claimed is this member's to run, whether members
    /// come or go or it stops - no one else will.
    fn launch_claimed(&mut self) {
        let (claimed, rest): (VecDeque<Item>, VecDeque<Item>) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|item| item.claimed);
        self.held = rest;
        for item in claimed {
            if let Some(key) = item.key.clone() {
                self.busy.insert((item.partition, key));
            }
            self.launch(item);
        }
    }

    /// Commits how far its runs have got; what the group says.
    async fn commit(&mut self) -> Result<GroupState, String> {
        let due = self.progress.due();
        if due.is_empty() {
            return Ok(GroupState::Stable);
        }
        let mut client = self.shared.lend().await.map_err(|e| self.fail(&e))?;
        let state = client
            .commit_member(&self.member, &due)
            .await
            .map_err(|e| self.fail(&e))?;
        // A commit the group refused (members came or went) stored nothing: it is made again, or the runs repeat.
        if state == GroupState::Stable {
            self.progress.committed.extend(due);
        }
        Ok(state)
    }

    async fn heartbeat(&mut self) -> Result<GroupState, String> {
        let mut client = self.shared.lend().await.map_err(|e| self.fail(&e))?;
        client.heartbeat(&self.member).await.map_err(|e| self.fail(&e))
    }

    /// Members came or went: its runs finish and are committed, then it joins again and reads on from where the
    /// group committed.
    async fn rejoin(&mut self) -> Result<(), String> {
        self.launch_claimed();
        self.drain(GRACE).await?;
        let _ = self.commit().await;
        self.held.clear();
        self.busy.clear();
        self.member = self
            .shared
            .lend_for_join()
            .await
            .map_err(|e| self.fail(&e))?
            .join_group(
                &self.group,
                &self.source,
                self.partitions,
                SESSION_MS,
                Some(&self.member),
            )
            .await
            .map_err(|e| self.fail(&e))?;
        self.read_positions().await
    }
}

fn event_of(
    record: &kafka_protocol::records::Record,
    (topic, partition, offset): (&str, i32, i64),
    enveloped: bool,
) -> Event {
    let bytes = record.value.as_deref().unwrap_or_default();
    let parsed = Value::parse_json(&String::from_utf8_lossy(bytes))
        .unwrap_or_else(|_| Value::text(String::from_utf8_lossy(bytes).as_ref()));
    if enveloped && let Value::Record(fields) = &parsed {
        return Event {
            value: fields.get("value").cloned().unwrap_or(Value::Null),
            details: fields.get("details").cloned().unwrap_or(Value::Null),
        };
    }
    let key = record
        .key
        .as_deref()
        .map(|k| String::from_utf8_lossy(k).into_owned());
    Event {
        value: parsed,
        details: Value::from_json(&json!({
            "trigger": "topic", "topic": topic, "partition": partition, "offset": offset, "key": key,
            "timestamp": record.timestamp,
        })),
    }
}

/// Writes a tick of `every` to the workflow's own topic, on the interval, counted from midnight UTC. In a cluster every
/// node writes each tick, to the same partition and naming its time: the member that reads that partition claims each
/// time (commits past it) before it runs it, so a schedule goes on while any node is up and never runs twice for one
/// time - across a node's loss too. A time whose run that loss cut short is not run again.
pub async fn schedule(
    id: String,
    every: Duration,
    shared: Arc<Shared>,
    mut stop: watch::Receiver<bool>,
) -> Result<(), String> {
    let every_ms = i64::try_from(every.as_millis()).unwrap_or(i64::MAX).max(1);
    loop {
        let now = now_ms();
        let due = (now / every_ms + 1) * every_ms;
        let wait = Duration::from_millis(u64::try_from(due - now).unwrap_or(0));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            _ = stop.changed() => return Ok(()),
        }
        if *stop.borrow() {
            return Ok(());
        }
        let queued = async {
            let mut client = shared.lend().await.map_err(|e| e.to_string())?;
            queue_scheduled(&mut client, &id, due).await
        };
        if let Err(e) = queued.await {
            tracing::warn!(workflow = id, error = e, "a scheduled run could not be queued");
        }
    }
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

/// Milliseconds since 1970 as RFC 3339 text in UTC.
pub fn iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map_or_else(
        || ms.to_string(),
        |t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_of_another_kind_never_goes_to_the_schedules_partition() {
        let turns: std::collections::BTreeSet<i32> = (0..1000).map(|now| turn_for(now, PARTITIONS)).collect();
        assert!(!turns.contains(&SCHEDULE_PARTITION), "{turns:?}");
        assert_eq!(
            turns,
            (1..PARTITIONS).collect(),
            "spread over every other partition"
        );
        assert_eq!(turn_for(7, 1), 0, "a topic of one partition has no other");
    }
}
