// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0
//! The errors a step's next try cannot mend, so a step with tries left fails at once on them instead of waiting
//! (a `retry: {attempts: 3, wait: 10s}` spent 30 seconds on a credential nobody had connected): a credential that is
//! not there, not connected or whose sign-in ran out, and a service that refused the key (401) or the access (403).
//! Every other error is tried again as before: a 429, a 5xx, a timeout, a network fault, and the 4xx a service may
//! answer otherwise a moment later (a 404 for a record just made, a 409).

use crate::app_files::oauth::{NOT_CONNECTED, RUN_OUT};

/// Words of the engine's own that say a credential is missing or cannot sign in.
const NOT_SIGNED_IN: &[&str] = &[
    NOT_CONNECTED,
    RUN_OUT,
    "its sign-in has run out",
    "there is no credential called",
    "add it under Credentials",
];

/// Whether trying a step again after `error` may go otherwise.
pub(crate) fn worth_again(error: &str) -> bool {
    !NOT_SIGNED_IN.iter().any(|w| error.contains(w))
        && !refused_key(error)
        // A message that may have been sent waits for a person, whatever the step's tries say.
        && !error.contains(crate::sending::MAY_HAVE_BEEN_SENT)
}

/// A service's answer 401 or 403, as the engine words it: "<service> answered 401: ...", "it answered 403".
fn refused_key(error: &str) -> bool {
    ["answered 401", "answered 403"].iter().any(|w| {
        error
            .match_indices(w)
            .any(|(at, _)| !error[at + w.len()..].starts_with(|c: char| c.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_credential_not_connected_or_refused_is_not_tried_again() {
        for error in [
            "gmail: it is not connected yet: connect it under Credentials",
            "gmail: its sign-in has run out: connect it again under Credentials",
            "there is no credential called \"shop\": add it under Credentials",
            "Gmail answered 401: Request had invalid authentication credentials.",
            "HubSpot answered 403: This app hasn't been granted all required scopes",
            "the service answered 401 {\"error\":\"invalid x-api-key\"}",
        ] {
            assert!(!worth_again(error), "{error}");
        }
    }

    #[test]
    fn what_may_go_otherwise_is_tried_again() {
        for error in [
            "Gmail answered 429: Too many requests",
            "Gmail answered 503: The service is unavailable",
            "Airtable answered 404: NOT_FOUND",
            "Shop answered 409: a conflict",
            "a timeout after 30 s",
            "Shop answered 4010: a status no service sends",
            "the error said 401 times",
        ] {
            assert!(worth_again(error), "{error}");
        }
    }
}
