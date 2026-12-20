// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A restore's test copy: an installation put back from a backup to be looked at, never to act on the world.
//!
//! It runs as the installation it was, with three differences, for as long as its marker is there:
//!
//! - **every trigger is paused.** No workflow's runner starts, so no schedule fires, nothing is polled, no topic's
//!   records start a run and no wait's deadline resumes one. Webhooks, forms, chats, MCP and A2A calls and the Run
//!   button are answered that this is a test copy, and nothing is kept to run later: a copy that goes live does not
//!   run what was sent to it while it was a test.
//! - **its steps reach nothing outside** (`Live::with_outbound_blocked`): every request a step makes - an HTTP call,
//!   an app's or a model's, a messenger's, an e-mail, a database - is refused with these words, and the steps that
//!   reach by other means only say what they would do, as in a test run. Nor does it sign in to an app, install a
//!   step's packages, run pipelines or send alerts.
//! - **the studio says so** on every page (the hold's words) and under Settings > Installation.
//!
//! A test run in the editor works as anywhere: it sends nothing. The marker is a file beside the log, written by
//! `openduct restore --test-copy` and by a restore drill; `openduct go-live` takes it off, and the next start is live.

use serde::Serialize;

/// What the studio is told of a test copy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TestCopy {
    /// The backup it was put back from (its file name), and when that backup was made.
    pub backup: String,
    pub made: String,
    /// When it was put back.
    pub restored: String,
    /// The command that takes the marker off, as it is typed for this copy.
    pub go_live: String,
}

impl TestCopy {
    /// The words the studio shows on every page.
    pub(crate) fn words(&self) -> String {
        format!(
            "This is a restore test copy of the backup {} (made {}), put back {}. Every trigger is paused - no \
             schedule fires, nothing is polled, webhooks and forms are turned away - and steps reach nothing outside. \
             A test run in the editor works as anywhere. To make it the real installation: stop it, run `{}`, and \
             start it again.",
            self.backup, self.made, self.restored, self.go_live
        )
    }

    /// What a request that would start a run, or reach outside, is told.
    pub(crate) fn refusal(&self) -> String {
        format!(
            "this is a restore test copy: nothing runs and nothing reaches outside until it goes live ({})",
            self.go_live
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_copy_says_what_it_is_and_how_it_goes_live() {
        let copy = TestCopy {
            backup: "openduct-backup-20261213-213501Z.tar.gz".to_owned(),
            made: "2026-12-13T21:35:01Z".to_owned(),
            restored: "2026-12-14T08:00:00Z".to_owned(),
            go_live: "openduct go-live --workspace /srv/copy".to_owned(),
        };
        let words = copy.words();
        assert!(words.starts_with("This is a restore test copy of the backup openduct-backup-"));
        assert!(words.contains("Every trigger is paused") && words.contains("reach nothing outside"));
        assert!(words.contains("`openduct go-live --workspace /srv/copy`"));
        let refused = copy.refusal();
        assert!(refused.starts_with("this is a restore test copy:"), "{refused}");
        assert!(refused.contains("openduct go-live"));
    }
}
