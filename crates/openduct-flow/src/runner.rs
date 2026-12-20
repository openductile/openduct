// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow kept running: its events read from its topic as a consumer group (so the nodes of a cluster share
//! them), each run recorded in the workflow's history, an event whose run failed set aside with the reason - and the
//! group's position committed only once all that is stored, so a run is never lost: a crash repeats it instead.
//!
//! Each workflow has three topics of its own: `<id>.in` (what its webhook, schedule and Run button write), `<id>.runs`
//! (its history, kept 14 days) and `<id>.failed` (events set aside, kept until run again). A workflow started by a
//! topic reads that topic instead of `<id>.in`. One with several triggers reads `<id>.in`, and each trigger's own
//! topic beside it (runner/several.rs).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{ClientError, Fetched, GroupState, Membership, Routed, Shared, records};
use serde_json::{Value as Json, json};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::MissedTickBehavior;

use crate::model::{Trigger, Workflow};
use crate::run::{Effects, Event};

use events::event_of;
pub use events::{name_of, named_json};
pub(crate) use keep::{Aside, keep};
use keep::{MAX_HOPS, hops_of};

mod catcherr; // CatchErr's tries later, kept by one member
mod events; // a record read, as the run it starts sees it
mod feed_poll; // web
mod gather; // a sender's quick messages gathered into one run
mod hold; // the installation's hold
mod keep; // a run kept in its history, a failed one set aside and sent on
mod lanes; // one run at a time for each sender, through waits too
mod messaging; // messaging
pub(crate) mod polling; // app triggers
mod queue;
mod resume;
mod rows; // sql databases
mod schedule; // a schedule's times, claimed, and taken up again when cut short
mod several; // a workflow with several triggers
mod start; // a record's run set going
mod storage_poll; // storage

pub use hold::{Hold, skipped_words};
pub use polling::{carry_seen, hold_polls}; // a credential renamed: its triggers go on where they were
pub(crate) use queue::lane_of; // one sender's events in one place
pub use queue::{queue, queue_with}; // an event for a run, kept
pub use schedule::schedule;
pub(crate) use schedule::{SCHEDULE_PARTITION, queue_scheduled, slot_of};
use schedule::{scheduled_slot, turn_for};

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
    // Several triggers: its own topic, and each one's that is read apart (runner/several.rs).
    if workflow.several() {
        return several::serve(workflow, shared, effects, stop, hold).await;
    }
    // forms-and-resume: a workflow started by another topic, or by another workflow's failures, whose runs may wait
    // reads its own topic too - for the events that say a waiting run's answer is in, and nothing else.
    if answers_apart(&workflow) {
        let answers = Runner::start(
            Arc::clone(&workflow),
            Arc::clone(&shared),
            Arc::clone(&effects),
            hold.clone(),
            Reads::Answers,
            several::Room::of(&workflow),
        );
        let room = several::Room::of(&workflow);
        let trigger = Runner::start(workflow, shared, effects, hold, Reads::Trigger, room);
        let (answers, trigger) = tokio::try_join!(answers, trigger)?;
        tokio::try_join!(serve_runner(answers, stop.clone()), serve_runner(trigger, stop))?;
        return Ok(());
    }
    let room = several::Room::of(&workflow);
    let runner = Runner::start(workflow, shared, effects, hold, Reads::Trigger, room).await?;
    serve_runner(runner, stop).await
}

/// Whether a workflow reads the events that say its waiting runs' answers are in apart from what starts its runs: one
/// started by another topic, or by another workflow's failures, with steps that wait.
fn answers_apart(workflow: &Workflow) -> bool {
    workflow.triggers.iter().any(|t| t.trigger.reads_apart())
        && !crate::waits::waiting_steps(workflow).is_empty()
}

/// What a runner reads.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reads {
    /// What starts the workflow's runs: its trigger's topic - its own, for a workflow with several.
    Trigger,
    /// The workflow's own topic, for the events that say a waiting run's answer is in: everything else there passed.
    Answers,
    /// The topic of the trigger so named, one of several that reads a topic of its own: a topic, another workflow's
    /// failures (runner/several.rs).
    Apart(String),
}

/// One runner's reading, until `stop` says so.
async fn serve_runner(mut runner: Runner, mut stop: watch::Receiver<bool>) -> Result<(), String> {
    let mut hold = runner.hold.clone();
    let room = Arc::clone(&runner.room);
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
        runner.close_due();
        runner.start_held();
        if !is_fetching && runner.wants_more() {
            let shared = Arc::clone(&runner.shared);
            let source = runner.source.clone();
            let from = runner.reading();
            fetching = Box::pin(async move { shared.fetch(&source, &from).await });
            is_fetching = true;
        }
        let closes = runner.windows.closes_in();
        let looks = runner.catcherr_in();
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
            () = tokio::time::sleep(closes.unwrap_or_default()), if closes.is_some() => false, // a window's time
            () = tokio::time::sleep(looks.unwrap_or_default()), if looks.is_some() => {
                runner.look_after_catcherr().await; // CatchErr's tries due
                false
            }
            // Several triggers: room given back by another reader's run, for one waiting here.
            () = room.freed(), if !runner.held.is_empty() => false,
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
/// A claimed time's work that is not a run: a poll, a renewal.
type Work = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Its runs' room given back, however it ends: a runner that fails leaves the room its workflow's other readers share.
impl Drop for Runner {
    fn drop(&mut self) {
        self.let_catcherr_go();
        self.room.give(self.taken);
    }
}

/// A record taken in, its run not started yet.
struct Item {
    partition: i32,
    offset: i64,
    key: Option<Bytes>,
    event: Event,
    original: Option<Bytes>,
    hops: u32,
    /// A scheduled time: committed (claimed) before it runs, so it runs once - a run cut short by a node's loss goes
    /// on from its journal on the member that takes the partition over (runner/schedule.rs).
    claimed: bool,
    /// What it kept of its steps before it was cut short: its journal, found as the partition was taken up.
    found: Option<crate::journal::Found>,
    /// Run again from its failed step: the run it is (its requests' keys made from that run's id), and the steps
    /// that had ended, as the record carries them.
    again: Option<String>,
    given: Option<Bytes>,
    /// When its record was written (milliseconds since 1970): a gathering window's times (runner/gather.rs).
    at: i64,
    /// A gathered run: the records it is for, the first its own; none for a record's own run.
    parts: Vec<gather::Part>,
    /// An event set aside behind its sender's run that waited, sent again: the id it was set aside as (runner/lanes.rs).
    unparked: Option<String>,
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
    /// The trigger whose topic it reads, one of several read apart: its runs' ids begin with its name, and their
    /// details say it.
    apart: Option<String>,
    /// Its runs' journal (journal/): the workflow's, or that trigger's own.
    journal: String,
    partitions: i32,
    member: Membership,
    /// How many runs may go at once, and how many of them are its own.
    room: Arc<several::Room>,
    taken: usize,
    progress: Progress,
    /// The latest scheduled time run, of each trigger (none: the workflow's one): the same time queued by another
    /// node is run once - also by a member that has just taken the partition over, which starts from the time its last
    /// reader ran.
    last_slot: HashMap<Option<String>, i64>,
    /// A scheduled time was taken in and its claim (the commit past it) is still to be made.
    to_claim: bool,
    held: VecDeque<Item>,
    /// A sender's records being gathered into one run (runner/gather.rs).
    windows: gather::Windows,
    /// CatchErr's tries later, when this runner keeps them (runner/catcherr.rs).
    catcherr: catcherr::Keeper,
    running: JoinSet<Finished>,
    /// Keys (in a partition) with a run going: the next record with one waits for it.
    busy: HashSet<(i32, Bytes)>,
    /// Records past the committed place that already have their run (runner/resume.rs).
    done: HashSet<(i32, i64)>,
    /// Whether the installation holds new runs (runner/hold.rs).
    hold: Hold,
    /// How far its runs' journals may be taken away (journal/).
    floors: Arc<crate::journal::Floors>,
    /// Its runs as a stop sees them: each handed over at its next step (journal/handover.rs).
    handover: Arc<crate::journal::Handover>,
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
        room: Arc<several::Room>,
    ) -> Result<Self, String> {
        let fail = |e: ClientError| format!("workflow {}: {e}", workflow.id);
        let topics = Topics::of(&workflow.id);
        let mut client = shared.lend().await.map_err(fail)?;
        prepare(&mut client, &workflow.id).await?;
        // How long its history keeps runs, as the workflow (or the installation) says.
        crate::runs::keep::retain(&mut client, &topics.runs, &workflow.runs.keep.keeping()).await;
        // What it reads: its workflow's one trigger's topic, the topic of one of several read apart, or its own.
        let reading = match &reads {
            Reads::Answers => None,
            Reads::Apart(name) => workflow.trigger_named(Some(name)).map(|t| &t.trigger),
            Reads::Trigger if workflow.several() => None,
            Reads::Trigger => workflow.triggers.first().map(|t| &t.trigger),
        };
        let (source, earliest, enveloped) = match reading {
            Some(Trigger::Topic { name, earliest, .. }) => (name.clone(), *earliest, false),
            // The other workflow's CatchErr, from what fails from now on (its topics made, should it never have run).
            Some(Trigger::Failed { workflow: other, .. }) => {
                prepare(&mut client, other).await?;
                (Topics::of(other).failed, false, true)
            }
            _ => (topics.input.clone(), true, true),
        };
        let failed_from = match reading {
            Some(Trigger::Failed { workflow: other, .. }) => Some(other.clone()),
            _ => None,
        };
        // Its own group: where it has read to is not the trigger's.
        let (group, apart, journal) = match &reads {
            Reads::Trigger => (topics.group.clone(), None, workflow.id.clone()),
            Reads::Answers => (
                format!("{}.answers", topics.group),
                None,
                format!("{}.answers", workflow.id),
            ),
            Reads::Apart(name) => (
                format!("{}.{name}", topics.group),
                Some(name.clone()),
                format!("{}.{name}", workflow.id),
            ),
        };
        let partitions = client.partition_count(&source).await.map_err(fail)?;
        // journal: where its runs keep their steps as they go - a reader of answers', and each trigger read apart's, its own.
        crate::journal::prepare(&mut client, &journal, partitions).await?;
        drop(client);
        let member = shared
            .lend_for_join()
            .await
            .map_err(fail)?
            .join_group(&group, &source, partitions, SESSION_MS, None)
            .await
            .map_err(fail)?;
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
            apart,
            journal,
            partitions,
            member,
            room,
            taken: 0,
            progress: Progress::new(BTreeMap::new()),
            last_slot: HashMap::new(),
            to_claim: false,
            held: VecDeque::new(),
            windows: gather::Windows::default(),
            catcherr: catcherr::Keeper::default(),
            running: JoinSet::new(),
            busy: HashSet::new(),
            done: HashSet::new(),
            hold,
            floors: Arc::default(),
            handover: Arc::default(),
            found: std::collections::HashMap::new(),
        };
        runner.read_positions().await?;
        Ok(runner)
    }

    fn fail(&self, e: &ClientError) -> String {
        format!("workflow {}: {e}", self.workflow.id)
    }

    /// What its runs' ids begin with: the name of the trigger it reads apart, and a dot; nothing for the others.
    fn run_id_prefix(&self) -> String {
        self.apart
            .as_ref()
            .map_or_else(String::new, |name| format!("{name}."))
    }

    /// The id of the run of record `offset` of `partition`: `<partition>-<offset>`, after the prefix.
    fn run_id(&self, partition: i32, offset: i64) -> String {
        format!("{}{partition}-{offset}", self.run_id_prefix())
    }

    /// A run, a poll or a time skipped set going: counted against the room its workflow's runs share.
    fn go(&mut self, task: impl Future<Output = Finished> + Send + 'static) {
        self.room.take();
        self.taken += 1;
        self.running.spawn(task);
    }

    /// One of its own ended: its room given back.
    fn ended(&mut self) {
        if self.taken > 0 {
            self.taken -= 1;
            self.room.give(1);
        }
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
            for (name, slot) in events::slots_before(&mut client, &self.source, &next).await {
                let last = self.last_slot.entry(name).or_insert(slot);
                *last = (*last).max(slot);
            }
        }
        // Its history keys runs by where their records are in the trigger's topic: not where the answers are (a run
        // going on from its answer is taken up once, by the runs that wait: waits/).
        if self.reads != Reads::Answers {
            self.done =
                resume::already_run(&mut client, &self.topics.runs, &next, &self.run_id_prefix()).await;
        }
        // journal: what the runs cut short had done, for each to take when it runs again - a scheduled time's too.
        let seal = self.effects.waits().and_then(|w| w.seal());
        let journal = self.journal.clone();
        let times = (self.reads == Reads::Trigger && self.enveloped && self.failed_from.is_none())
            .then_some(SCHEDULE_PARTITION);
        let topic = crate::journal::topic_of(&journal);
        let (mut found, ends) = crate::journal::scan(
            &mut client,
            (&topic, &journal),
            &next,
            times,
            &self.done,
            seal.as_ref(),
        )
        .await;
        self.floors.begin(ends);
        for (&(partition, offset), f) in &found {
            self.floors.needs(partition, offset, f.first);
        }
        if times.is_some() {
            self.take_up_cut_short(&mut client, &mut found, &next).await;
        }
        self.found = found;
        self.progress = Progress::new(next);
        Ok(())
    }

    /// Takes away what the journals of runs no longer going hold: up to the first record a run going needs.
    async fn trim_journals(&mut self) {
        let due = self.floors.due();
        if due.is_empty() {
            return;
        }
        let topic = crate::journal::topic_of(&self.journal);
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
            && (self.held.len() < self.room.at_once() || (self.hold.is_on() && self.partitions > 1))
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
        // Another workflow's CatchErr: its marks (a record tried, run again, resolved) are no failures.
        if self.failed_from.is_some() && crate::catcherr::is_mark(record) {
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
            event = crate::runs::failures::failed_event(record, other, event);
        }
        // Several triggers: a run says which started it - one read apart is named here, and set aside as its event
        // (its value and its details), so run again from the workflow's own topic it is still that trigger's.
        let mut original = record.value.clone();
        if let Some(name) = &self.apart {
            event.details = events::named(event.details, name);
            let as_json =
                |v: &openduct_expr::Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
            original = Some(Bytes::from(envelope(
                &as_json(&event.value),
                &as_json(&event.details),
            )));
        } else if self.workflow.several() {
            event = self.failed_run_named(event);
        }
        let mut claimed = false;
        if let Some(slot) = scheduled_slot(record).filter(|_| self.enveloped) {
            let name = name_of(&event.details);
            if self.last_slot.get(&name).is_some_and(|last| slot <= *last) {
                return;
            }
            self.last_slot.insert(name, slot);
            claimed = true;
            self.to_claim = true;
        } else if let Some((of, n)) = crate::catcherr::try_of(record)
            .filter(|_| self.enveloped && self.failed_from.is_none() && partition == SCHEDULE_PARTITION)
        {
            // A try of a record in CatchErr: claimed as a time is, so it runs once (runner/catcherr.rs).
            if !self.claim_try(of, n) {
                return;
            }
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
        let item = Item {
            partition,
            offset: record.offset,
            key: record.key.clone(),
            event,
            original,
            hops,
            claimed,
            found: self.found.remove(&(partition, record.offset)),
            given: again.as_ref().and_then(|_| header(crate::journal::STEPS)),
            again,
            at: record.timestamp,
            parts: Vec::new(),
            unparked: header(lanes::UNPARKED).map(|v| String::from_utf8_lossy(&v).into_owned()),
        };
        self.place(item);
    }

    /// A failed run another workflow sent here (its `on_failure`), in a workflow with several triggers: named for
    /// the trigger that takes them. Any other event says its trigger already, or has none to say (the Run button with
    /// no trigger of its own, a run of another workflow's step).
    fn failed_run_named(&self, event: Event) -> Event {
        let sent = matches!(&event.details, openduct_expr::Value::Record(d)
            if d.get("trigger").map(crate::template::as_text).as_deref() == Some("failed"));
        let taker = self
            .workflow
            .triggers_where(|t| matches!(t, Trigger::FailedRuns))
            .find_map(|t| t.name.clone());
        match taker {
            Some(name) if sent => Event {
                value: event.value,
                details: events::failed_run_named(event.details, &name),
            },
            _ => event,
        }
    }

    /// Starts the records waiting, in order, while there is room: one whose key has a run going (or waiting before
    /// it) waits on.
    fn start_held(&mut self) {
        let mut blocked: HashSet<(i32, Bytes)> = HashSet::new();
        let mut kept = VecDeque::new();
        while let Some(item) = self.held.pop_front() {
            if self.room.full() {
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

    fn finished(&mut self, done: Result<Finished, tokio::task::JoinError>) -> Result<(), String> {
        self.ended();
        let (partition, offset, key, kept) =
            done.map_err(|e| format!("workflow {}: a run stopped unexpectedly: {e}", self.workflow.id))?;
        let riders = self.windows.riders(partition, offset); // a gathered run's other records
        if let Some(open) = self.progress.open.get_mut(&partition) {
            open.remove(&offset);
            for other in riders {
                open.remove(&other);
            }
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
        let run = self.run_id(item.partition, item.offset);
        let seal = self.effects.waits().and_then(|w| w.seal());
        let found = item.found.as_ref();
        let given = item
            .given
            .as_deref()
            .and_then(|b| serde_json::from_slice::<Vec<Json>>(b).ok())
            .unwrap_or_default();
        let progress = crate::journal::Progress::new(
            Arc::clone(&self.shared),
            &self.journal,
            (item.partition, item.offset),
            found.map_or(0, |f| f.chain.entries.len()),
            Arc::clone(&self.floors),
            seal,
            Arc::clone(&self.handover),
        );
        crate::journal::Resume {
            chain: found.map(|f| f.chain.clone()),
            given,
            progress: Some(Arc::new(progress)),
            // A reader of answers: its records' places are not the trigger's, so its requests' keys are made apart
            // from those runs' (a run going on from its answer makes them from its first part's: waits/).
            key_base: match self.reads {
                Reads::Answers => format!("answer-{run}"),
                Reads::Trigger | Reads::Apart(_) => item.again.clone().unwrap_or(run),
            },
        }
    }

    /// Hands its runs over: each stops at the start of its next step, what it did written to its journal, to go on
    /// where its record is run next (journal/handover.rs) - let go the moment all have and no step is going. A run
    /// whose journal does not hold it finishes, for at most `within`; those still going then are stopped, to run again.
    async fn drain(&mut self, within: Duration) -> Result<(), String> {
        self.handover.stop();
        let until = tokio::time::Instant::now() + within;
        while !self.running.is_empty() && !self.handover.settled(self.running.len()) {
            tokio::select! {
                done = self.running.join_next() => match done {
                    Some(done) => self.finished(done)?,
                    None => break,
                },
                () = self.handover.changed() => {}
                () = tokio::time::sleep_until(until) => break,
            }
        }
        self.running.abort_all();
        while self.running.join_next().await.is_some() {
            self.ended();
        }
        self.handover.reset();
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
        self.windows.clear();
        self.busy.clear();
        self.let_catcherr_go();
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
