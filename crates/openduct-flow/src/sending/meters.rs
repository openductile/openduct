// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What send steps did across this process, as totals: messages sent, held back because their key was sent before,
//! left uncertain, and addresses left out as suppressed. No workspace or workflow is named.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};

static SENT: AtomicU64 = AtomicU64::new(0);
static ALREADY_SENT: AtomicU64 = AtomicU64::new(0);
static UNCERTAIN: AtomicU64 = AtomicU64::new(0);
static SUPPRESSED: AtomicU64 = AtomicU64::new(0);

/// What a send step came to.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Counted {
    Sent,
    AlreadySent,
    Uncertain,
    /// This many addresses left out.
    Suppressed(u64),
}

pub(crate) fn count(what: Counted) {
    let (counter, n) = match what {
        Counted::Sent => (&SENT, 1),
        Counted::AlreadySent => (&ALREADY_SENT, 1),
        Counted::Uncertain => (&UNCERTAIN, 1),
        Counted::Suppressed(n) => (&SUPPRESSED, n),
    };
    counter.fetch_add(n, Ordering::Relaxed);
}

/// The totals, in the Prometheus text format.
pub(crate) fn write(out: &mut String) {
    let lines = [
        (
            "openduct_email_sent_total",
            "Messages send steps handed to a mail server or a provider.",
            &SENT,
        ),
        (
            "openduct_email_already_sent_total",
            "Messages not sent because their once key had been sent before.",
            &ALREADY_SENT,
        ),
        (
            "openduct_email_uncertain_total",
            "Messages that may have been sent: handed over and never confirmed.",
            &UNCERTAIN,
        ),
        (
            "openduct_email_suppressed_total",
            "Addresses left out of a message because the suppression list holds them.",
            &SUPPRESSED,
        ),
    ];
    for (name, help, counter) in lines {
        let _ = writeln!(out, "# HELP {name} {help}");
        let _ = writeln!(out, "# TYPE {name} counter");
        let _ = writeln!(out, "{name} {}", counter.load(Ordering::Relaxed));
    }
}
