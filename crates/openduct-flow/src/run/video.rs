// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `make_video` step in a run ([`crate::ai_make::video`]): the video asked for, then its job checked every 5
//! seconds, as both services' own examples do, until it is made, fails, or the step's `timeout` passes - and then
//! cancelled where the service has a way to.
//!
//! A video takes minutes. A workflow's own run, where it may wait, checks in the step for its first 30 seconds,
//! then waits on the log - not in memory, its worker free - and is taken up again every 30 seconds for one check,
//! as a wait for a time is ([`crate::waits`]); the job's id is kept with it, so a restart checks the same job
//! rather than asking for (and paying for) another. A run that cannot wait - a step in a parallel step's branch, a
//! workflow run as an agent's tool, one run by hand in the editor, one started by a topic without `may_wait` - checks
//! in the step, for at most 10 minutes.

use std::time::Duration;

use openduct_expr::Value;

use super::pause::Mode;
use super::{Done, Run};
use crate::ai_make::Fields;
use crate::ai_make::video::{self, Checked, EVERY, Job, Started};
use crate::apps::Credential;
use crate::model::Step;
use crate::waits::{OnTimeout, Waiting};

/// Checks made in the step before a run that may wait waits on the log: its first 30 seconds.
const IN_STEP: u32 = 6;
/// How long such a run waits on the log between its checks.
const BETWEEN: Duration = Duration::from_secs(30);
/// The longest a run that cannot wait on the log checks in the step.
const MOST_HELD: Duration = Duration::from_secs(600);
/// Checks in a row that may miss - the service unreachable or busy - before the step fails.
const MISSES: u32 = 3;

impl Run<'_> {
    pub(super) async fn make_video(
        &self,
        step: &Step,
        credential: &Credential,
        fields: &Fields,
    ) -> Result<Done, String> {
        let token = match self.segment.mode() {
            Mode::Pause => self.segment.token(&step.name),
            _ => None,
        };
        // Going on after a wait: the job it waited on. Otherwise the video is asked for now.
        let resumed = self.segment.take_answer(&step.name);
        let mut job = match &resumed {
            Some(answer) => Job::of_held(answer.held.as_ref())?,
            None => match video::start(self.effects, &self.files, credential, fields).await? {
                Started::Shown(shown) => return Ok(Done::Value(Value::from_json(&shown))),
                Started::Job(job) => job,
            },
        };
        let most = if token.is_some() {
            job.timeout_ms
        } else {
            job.timeout_ms.min(ms(MOST_HELD))
        };
        // A run taken up again checks at once, once; one that has just asked waits before its first check.
        let here_most = if resumed.is_some() { 1 } else { IN_STEP };
        let mut here = 0;
        let mut missed = 0;
        loop {
            if resumed.is_none() || here > 0 {
                self.effects.sleep(EVERY).await;
            }
            match video::check(self.effects, &self.files, credential, &job).await? {
                Checked::Made(mut made) => {
                    job.checks += 1;
                    let now = crate::runner::now_ms();
                    crate::apps::put(
                        &mut made,
                        "metrics",
                        serde_json::json!({ "latency_ms": job.waited_ms(now), "checks": job.checks }),
                    );
                    return Ok(Done::Value(Value::from_json(&made)));
                }
                Checked::Making => missed = 0,
                Checked::Missed(why) => {
                    missed += 1;
                    if missed >= MISSES {
                        return Err(format!(
                            "{} could not be reached to check the video (id {}): {why}",
                            job.service().map_or("the service", video::Service::name),
                            job.id
                        ));
                    }
                }
            }
            job.checks += 1;
            here += 1;
            let now = crate::runner::now_ms();
            let waited = job.waited_ms(now);
            if waited >= most {
                let within = Duration::from_millis(u64::try_from(most).unwrap_or(0));
                let mut why = video::given_up(self.effects, credential, &job, within).await;
                if token.is_none() && most < job.timeout_ms {
                    why.push_str(
                        ", where the run can wait (a workflow's own run, not a parallel branch or one run by hand)",
                    );
                }
                return Err(why);
            }
            if let Some(token) = &token
                && here >= here_most
            {
                let until = now.saturating_add(ms(BETWEEN).min(most - waited));
                return Ok(Done::Pause(Box::new(Waiting {
                    step: step.name.clone(),
                    kind: "time".to_owned(),
                    token: token.clone(),
                    form: None,
                    until,
                    on_timeout: OnTimeout::Continue,
                    since: now,
                    sent: None,
                    asked: None,
                    agent: None,
                    held: Some(job.held()),
                    within: Vec::new(),
                })));
            }
        }
    }
}

fn ms(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}
