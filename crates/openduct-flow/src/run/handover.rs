// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A step of a run its runner runs, with its journal ([`crate::journal`]): its record written once it has ended - at
//! once for a step that acts outside - and, at its start, where a runner that stops hands the run over: the run stops
//! there for good, what it did written, to go on from that step where its record is run next
//! ([`crate::journal::Handover`]). The step going when the stop came ends first.

use openduct_expr::Value;

use super::{Flow, Run};
use crate::journal::{Going, Next};
use crate::model::{Kind, Step};

impl Run<'_> {
    pub(super) async fn step(
        &mut self,
        step: &Step,
        scope: &[(String, Value)],
    ) -> Result<Flow, (String, String)> {
        let within = self.segment.within;
        let going = self.starts(step).await;
        // The steps inside one a stop waits for (an agent's tools, an AI step's routes) go as it goes.
        self.segment.within = within || going.is_some();
        let flow = self.step_itself(step, scope).await;
        // Its answer against the shape kept of it, before any step after it reads it - and before its record is
        // handed over, so a run taken up again runs a step it stopped at.
        let flow = self.shape_checked(step, flow).await;
        self.segment.within = within;
        // journal: what it recorded handed over, and written once a step that acts outside has ended.
        self.hand_over();
        if let (Some(progress), Ok(_)) = (&self.segment.progress, &flow)
            && (!only_works_out(&step.kind) || progress.due())
        {
            progress.save().await;
        }
        drop(going);
        flow
    }

    /// A step about to start: counted while it goes, when a stop waits for it - or, its runner stopping, the run stops
    /// here, what it did written first. Nothing for a run with no journal (a test run, a preview, a try in the
    /// editor), and for a step inside one a stop waits for.
    async fn starts(&mut self, step: &Step) -> Option<Going> {
        let progress = self.segment.progress.clone()?;
        if self.segment.within {
            return None;
        }
        match progress.next_step(waited(&step.kind)) {
            Next::Go(going) => going,
            Next::Stop => {
                self.hand_over();
                progress.save().await;
                // Back only when its journal does not hold the run: it goes on.
                progress.stop_here().await;
                None
            }
        }
    }
}

/// Whether a stop waits for a step to end: every step but those that hold others - a branch, a loop, a workflow it
/// runs - whose steps are waited for themselves.
fn waited(kind: &Kind) -> bool {
    !matches!(
        kind,
        Kind::If { .. }
            | Kind::Switch { .. }
            | Kind::ForEach { .. }
            | Kind::Parallel(_)
            | Kind::Repeat(_)
            | Kind::RunWorkflow { .. }
    )
}

/// Whether a step only works something out from what the run has - its record is written to the journal with the
/// next step's that acts outside - rather than reach outside, or take a while.
fn only_works_out(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Set(_)
            | Kind::Where(_)
            | Kind::If { .. }
            | Kind::Switch { .. }
            | Kind::ForEach { .. }
            | Kind::Parallel(_)
            | Kind::Repeat(_)
            | Kind::List(_)
            | Kind::Group(_)
            | Kind::Merge(_)
            | Kind::DateTime(_)
            | Kind::RunData(_)
            | Kind::Stop { .. }
            | Kind::Lookup { .. }
    )
}
