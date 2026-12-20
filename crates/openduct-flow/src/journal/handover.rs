// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A runner that stops - its program told to stop, or its group shared out again - hands its runs over rather than
//! cut them off: each run stops at the start of its next step, what it did written to its journal, and goes on from
//! that step where its record is run next (here once the program starts again, or on the member the partition went
//! to). The step going when the stop came ends first; the runner lets its runs go the moment every one has stopped so
//! and no step is going - or, for a run whose journal cannot hold it (Keep nothing with no key, a journal full or not
//! written), once it has ended or the runner's time to stop is up, as before.
//!
//! A step that holds others (a branch, a loop, a workflow it runs) is not waited for itself: the steps inside it are.
//! Inside a step that is waited for (an agent's tools, an AI step's routes), steps neither stop nor are counted: that
//! step is what the stop waits for.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// A runner's runs, as a stop sees them.
#[derive(Debug, Default)]
pub(crate) struct Handover {
    stopping: AtomicBool,
    /// Steps going now, in all its runs.
    going: AtomicUsize,
    /// Runs that have stopped at a step's start, for good.
    stopped: AtomicUsize,
    changed: tokio::sync::Notify,
}

/// What a run does at a step's start.
#[derive(Debug)]
pub(crate) enum Next {
    /// It takes the step - counted while it goes, when it is one a stop waits for.
    Go(Option<Going>),
    /// Its runner stops: the run stops here.
    Stop,
}

/// A step going, counted until it ends.
#[derive(Debug)]
pub(crate) struct Going(Arc<Handover>);

impl Drop for Going {
    fn drop(&mut self) {
        self.0.going.fetch_sub(1, Ordering::SeqCst);
        self.0.changed.notify_one();
    }
}

impl Handover {
    /// A run about to take a step (`waited`: one a stop waits for).
    pub(crate) fn next(self: &Arc<Self>, waited: bool) -> Next {
        // Counted first, then the stop looked at - as the runner says it stops first, then counts: one of the two
        // sees the other.
        if waited {
            self.going.fetch_add(1, Ordering::SeqCst);
        }
        if self.stopping.load(Ordering::SeqCst) {
            if waited {
                self.going.fetch_sub(1, Ordering::SeqCst);
                self.changed.notify_one();
            }
            return Next::Stop;
        }
        Next::Go(waited.then(|| Going(Arc::clone(self))))
    }

    /// The runner stops: its runs stop at their next step.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    /// A run has stopped for good, its journal written.
    pub(crate) fn stopped(&self) {
        self.stopped.fetch_add(1, Ordering::SeqCst);
        self.changed.notify_one();
    }

    /// Whether every one of the `left` runs still held has stopped, and no step is going: they may be let go.
    pub(crate) fn settled(&self, left: usize) -> bool {
        self.stopping.load(Ordering::SeqCst)
            && self.going.load(Ordering::SeqCst) == 0
            && self.stopped.load(Ordering::SeqCst) >= left
    }

    /// Resolves when a step ends or a run stops.
    pub(crate) async fn changed(&self) {
        self.changed.notified().await;
    }

    /// The runs let go: the runner reads on, its runs going as before.
    pub(crate) fn reset(&self) {
        self.stopped.store(0, Ordering::SeqCst);
        self.stopping.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_waits_for_the_steps_going_and_the_runs_to_stop() {
        let handover = Arc::new(Handover::default());
        let going = match handover.next(true) {
            Next::Go(going) => going,
            Next::Stop => panic!("not stopping yet"),
        };
        assert!(going.is_some(), "counted");
        assert!(
            matches!(handover.next(false), Next::Go(None)),
            "a step that holds others is not"
        );
        handover.stop();
        assert!(!handover.settled(1), "a step is going, a run has not stopped");
        assert!(matches!(handover.next(true), Next::Stop), "no step starts");
        drop(going);
        assert!(!handover.settled(1), "its run has not stopped");
        handover.stopped();
        assert!(handover.settled(1));
        assert!(!handover.settled(2), "another run still goes on");
        handover.reset();
        assert!(!handover.settled(0));
        assert!(matches!(handover.next(true), Next::Go(Some(_))));
    }
}
