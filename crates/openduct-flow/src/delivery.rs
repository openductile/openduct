// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What became of a request a step sent outside, and whether the step may send it again.
//!
//! Every request a run sends is one of three:
//!
//! - **Not sent**: the name did not resolve, the connection was refused or timed out, the TLS handshake failed, the
//!   address was refused before anything went out, or the connection broke before the request's last byte was handed
//!   over. Nothing can have been done with it.
//! - **Answered**, with its status: the service said what became of it.
//! - **May have arrived**: the request was sent whole, and no answer that settles it came back - a timeout, a
//!   connection reset or closed, an answer cut off, a gateway's 502 or 504, or a 500. The service may have done what
//!   it asked, and the answer was lost on the way back.
//!
//! Where 500 and 503 belong, by RFC 9110: 503 is "unable to handle the request" (section 15.6.4), a request the
//! server did not handle, so it is **answered** and tried again as before. 500 is "an unexpected condition that
//! prevented it from fulfilling the request" (section 15.6.1): it does not say how much was done before the
//! condition struck, so the request **may have arrived**. Section 9.2.2 says a client should not retry a
//! non-idempotent request automatically unless it knows the request was never applied, and a 500 does not say that.
//! A 5xx code a client does not recognise is to be treated as a 500 (section 15), so it may have arrived too. The
//! 5xx codes that say the request was not acted on are answered: 501, 503, 505 (RFC 9110), 506 (RFC 2295), 507
//! (RFC 4918), 510 (RFC 2774) and 511 (RFC 6585).
//!
//! A step whose request may have arrived is not tried again when that request changes something - a write is never
//! repeated blindly - unless repeating it is safe: its method is idempotent by RFC 9110 (GET, HEAD, OPTIONS, TRACE,
//! PUT, DELETE) or it only reads (an app's action not marked as a write, a model asked); the app says its service
//! honours the key OpenDuct sends ([`crate::app_files::KeyHeader`]); or the step says so itself
//! (`retry: {after_may_have_arrived: true}`). Not sent, and every answer that is not one of those above (a 429, a
//! 503), are tried again as before.
//!
//! What a step's requests came to is watched while it runs ([`watched`]), each request said as it ends ([`note`]) by
//! the effects that send it; the step's record and its result say the kind ([`Failure`]).

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value as Json, json};

/// What became of a request sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// It never left whole: nothing can have been done with it.
    NotSent,
    /// The service answered, with this status.
    Answered(u16),
    /// It was sent whole and no answer settled it; with the status of an answer that did not (a 502, a 504, a 500).
    MayHaveArrived(Option<u16>),
}

/// The word a workflow reads for a step whose request may have arrived: `steps.<name>.error_kind`.
pub const MAY_HAVE_ARRIVED: &str = "may_have_arrived";
/// The word for a step that failed with no request of its own to say why (a formula, a credential not connected).
pub const FAILED: &str = "failed";

/// The header a record set aside to CatchErr carries the kind of its failed step's error in.
pub const KIND_HEADER: &str = "openduct-error-kind";
/// The header a record set aside to CatchErr carries when running it again may send its failed step's request twice.
pub const TWICE_HEADER: &str = "openduct-may-send-twice";

/// The words an error carries when its request may have arrived and changes something: so a person reading it (in
/// CatchErr, an alert) knows, and a history that keeps no words can still say it.
pub const MAY_HAVE_ARRIVED_SAID: &str = "the request was sent and may have arrived";

impl Delivery {
    /// A request answered with `status`.
    #[must_use]
    pub fn answered(status: u16) -> Self {
        if unsettled(status) {
            Self::MayHaveArrived(Some(status))
        } else {
            Self::Answered(status)
        }
    }

    /// A request answered with `status` whose answer could not be read whole: a status that says it was not acted on
    /// (4xx, and the 5xx that say so) settles it; any other may have been acted on.
    #[must_use]
    pub fn cut_short(status: u16) -> Self {
        match Self::answered(status) {
            Self::Answered(s) if s < 400 => Self::MayHaveArrived(Some(s)),
            other => other,
        }
    }

    /// The word a workflow reads it by: `not_sent`, `answered` or `may_have_arrived`.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::NotSent => "not_sent",
            Self::Answered(_) => "answered",
            Self::MayHaveArrived(_) => MAY_HAVE_ARRIVED,
        }
    }

    /// The status it was answered with, if any.
    #[must_use]
    pub fn status(self) -> Option<u16> {
        match self {
            Self::NotSent => None,
            Self::Answered(s) => Some(s),
            Self::MayHaveArrived(s) => s,
        }
    }

    #[must_use]
    pub fn may_have_arrived(self) -> bool {
        matches!(self, Self::MayHaveArrived(_))
    }

    /// The delivery a history's words name: `not_sent`, `answered` (with its status) or `may_have_arrived`.
    #[must_use]
    pub fn of_word(word: &str, status: Option<u16>) -> Option<Self> {
        match (word, status) {
            ("not_sent", _) => Some(Self::NotSent),
            ("answered", Some(s)) => Some(Self::Answered(s)),
            (MAY_HAVE_ARRIVED, s) => Some(Self::MayHaveArrived(s)),
            _ => None,
        }
    }
}

/// Whether an answer of `status` leaves it unsettled whether the request was acted on (see the module's words).
fn unsettled(status: u16) -> bool {
    (500..=599).contains(&status) && !matches!(status, 501 | 503 | 505 | 506 | 507 | 510 | 511)
}

/// Whether sending a request again does no more than sending it once, by itself: its method is idempotent by RFC 9110
/// (section 9.2.2), or it only reads (`read`: an app's action not marked as a write, a model asked).
#[must_use]
pub fn repeatable(method: &str, read: bool) -> bool {
    read || ["GET", "HEAD", "OPTIONS", "TRACE", "PUT", "DELETE"]
        .iter()
        .any(|m| m.eq_ignore_ascii_case(method))
}

/// One request a step sent, as it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sent {
    pub delivery: Delivery,
    /// Sending it again does no more than sending it once ([`repeatable`]).
    pub repeatable: bool,
}

impl Sent {
    /// It may have arrived, and sending it again may do twice what it asked.
    #[must_use]
    pub fn unsettled_write(self) -> bool {
        self.delivery.may_have_arrived() && !self.repeatable
    }
}

/// What a step's try sent: its last request, and the first that changes something and may have arrived.
#[derive(Debug, Default)]
struct Seen {
    last: Option<Sent>,
    unsettled: Option<Sent>,
}

/// Where a step's try keeps what its requests came to.
#[derive(Debug, Clone, Default)]
pub(crate) struct Watch(Arc<Mutex<Seen>>);

impl Watch {
    /// What the try's requests came to, as the step is judged by: the first request that changes something and may
    /// have arrived - trying the step again would send it again - else the last one sent.
    pub(crate) fn outcome(&self) -> Option<Sent> {
        let seen = self.0.lock().ok()?;
        seen.unsettled.or(seen.last)
    }
}

tokio::task_local! {
    static WATCH: Watch;
}

/// Runs `work` - one try of a step - with what its requests come to kept in `watch`.
pub(crate) async fn watched<F: Future>(watch: &Watch, work: F) -> F::Output {
    WATCH.scope(watch.clone(), work).await
}

/// A request of the step going on this task ended as `sent` (nothing outside a step's try: a trigger's poll).
pub(crate) fn note(sent: Sent) {
    let _ = WATCH.try_with(|watch| {
        if let Ok(mut seen) = watch.0.lock() {
            seen.last = Some(sent);
            if sent.unsettled_write() && seen.unsettled.is_none() {
                seen.unsettled = Some(sent);
            }
        }
    });
}

/// What the requests of the step going on this task have come to so far, as it is judged by (none outside a step's
/// try): a send step reads it to say whether a message it handed over may have gone.
pub(crate) fn seen() -> Option<Sent> {
    WATCH.try_with(Watch::outcome).ok().flatten()
}

/// Whether a step that failed with `error`, its requests having come to `sent`, is tried again (it has tries left):
/// not when its request changes something and may have arrived, unless a repeat is `protected` - the service honours
/// the key it carries, or the step says it may send twice.
pub(crate) fn again(error: &str, sent: Option<Sent>, protected: bool) -> bool {
    crate::run::worth_again(error) && (protected || !sent.is_some_and(Sent::unsettled_write))
}

/// `error`, with what a person reading it should know: that a request that changes something may have arrived, and -
/// when that held it back from a try it had left - that it was not sent again.
pub(crate) fn said(sent: Option<Sent>, error: String, held_back: bool) -> String {
    if !sent.is_some_and(Sent::unsettled_write) || error.contains(MAY_HAVE_ARRIVED_SAID) {
        return error;
    }
    if held_back {
        format!("{error} - {MAY_HAVE_ARRIVED_SAID}, so it was not sent again")
    } else {
        format!("{error} - {MAY_HAVE_ARRIVED_SAID}")
    }
}

/// How a failed step's requests ended, as its record and its result keep it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    pub delivery: Delivery,
    /// Sending it again may do twice what it did: it may have arrived, it changes something, and the step did not say
    /// a repeat does no harm. A key the service honours does not clear it: a service keeps a key only for a while
    /// (minutes to days), and a run is run again when a person gets to it. Running it again asks first.
    pub may_send_twice: bool,
}

impl Failure {
    /// The failure of a step whose requests came to `sent`; `twice_is_fine` when the step says a repeat does no harm.
    pub(crate) fn of(sent: Option<Sent>, twice_is_fine: bool) -> Option<Self> {
        sent.map(|s| Self {
            delivery: s.delivery,
            may_send_twice: s.unsettled_write() && !twice_is_fine,
        })
    }

    /// Its fields, as a failed step's result and its record have them beside `error`: `error_kind`, `error_status`,
    /// and `may_send_twice` when it may.
    pub fn fields(failure: Option<Self>) -> Map<String, Json> {
        let mut fields = Map::new();
        let kind = failure.map_or(FAILED, |f| f.delivery.word());
        fields.insert("error_kind".to_owned(), json!(kind));
        if let Some(status) = failure.and_then(|f| f.delivery.status()) {
            fields.insert("error_status".to_owned(), json!(status));
        }
        if failure.is_some_and(|f| f.may_send_twice) {
            fields.insert("may_send_twice".to_owned(), json!(true));
        }
        fields
    }

    /// The failure a record from a history names (`error_kind`, `error_status`, `may_send_twice`), if it names one.
    #[must_use]
    pub fn from_json(record: &Json) -> Option<Self> {
        let status = record
            .get("error_status")
            .and_then(Json::as_u64)
            .and_then(|s| u16::try_from(s).ok());
        let delivery = Delivery::of_word(record.get("error_kind")?.as_str()?, status)?;
        Some(Self {
            delivery,
            may_send_twice: record.get("may_send_twice") == Some(&Json::Bool(true)),
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_gateway_that_lost_the_answer_and_a_500_may_have_arrived_a_503_was_not_handled() {
        for status in [500, 502, 504, 508, 520, 524, 599] {
            assert_eq!(
                Delivery::answered(status),
                Delivery::MayHaveArrived(Some(status)),
                "{status}"
            );
        }
        for status in [200, 201, 301, 400, 404, 409, 429, 501, 503, 505, 507, 511] {
            assert_eq!(Delivery::answered(status), Delivery::Answered(status), "{status}");
        }
        // An answer cut short: a refusal settles it, a success or a 3xx does not.
        assert_eq!(Delivery::cut_short(201), Delivery::MayHaveArrived(Some(201)));
        assert_eq!(Delivery::cut_short(422), Delivery::Answered(422));
        assert_eq!(Delivery::cut_short(504), Delivery::MayHaveArrived(Some(504)));
    }

    #[test]
    fn an_idempotent_method_or_a_read_is_safe_to_send_again() {
        for method in ["GET", "head", "OPTIONS", "TRACE", "PUT", "delete"] {
            assert!(repeatable(method, false), "{method}");
        }
        assert!(!repeatable("POST", false));
        assert!(!repeatable("PATCH", false));
        assert!(repeatable("POST", true), "a model asked, an app's read");
    }

    #[tokio::test]
    async fn a_try_is_judged_by_its_write_that_may_have_arrived_before_its_last_request() {
        let watch = Watch::default();
        watched(&watch, async {
            note(Sent {
                delivery: Delivery::MayHaveArrived(None),
                repeatable: false,
            });
            note(Sent {
                delivery: Delivery::Answered(200),
                repeatable: true,
            });
        })
        .await;
        assert_eq!(watch.outcome().unwrap().delivery, Delivery::MayHaveArrived(None));
        // Outside a try nothing is kept.
        note(Sent {
            delivery: Delivery::NotSent,
            repeatable: false,
        });
        let other = Watch::default();
        assert_eq!(other.outcome(), None);
        let reads = Watch::default();
        watched(&reads, async {
            note(Sent {
                delivery: Delivery::MayHaveArrived(None),
                repeatable: true,
            });
            note(Sent {
                delivery: Delivery::NotSent,
                repeatable: true,
            });
        })
        .await;
        assert_eq!(reads.outcome().unwrap().delivery, Delivery::NotSent);
    }

    #[test]
    fn a_write_that_may_have_arrived_is_tried_again_only_when_a_repeat_is_safe() {
        let write = Some(Sent {
            delivery: Delivery::MayHaveArrived(None),
            repeatable: false,
        });
        assert!(!again("no answer in time", write, false));
        assert!(
            again("no answer in time", write, true),
            "a key honoured, or the step says so"
        );
        let read = Some(Sent {
            delivery: Delivery::MayHaveArrived(None),
            repeatable: true,
        });
        assert!(again("no answer in time", read, false));
        let not_sent = Some(Sent {
            delivery: Delivery::NotSent,
            repeatable: false,
        });
        assert!(again("connection refused", not_sent, false));
        let busy = Some(Sent {
            delivery: Delivery::Answered(429),
            repeatable: false,
        });
        assert!(again("answered 429: slow down", busy, false));
        assert!(
            !again("answered 401: no", busy, false),
            "what a next try cannot mend still is not tried"
        );
    }

    #[test]
    fn a_failure_is_kept_as_its_kind_its_status_and_whether_it_may_send_twice() {
        let sent = Some(Sent {
            delivery: Delivery::MayHaveArrived(Some(504)),
            repeatable: false,
        });
        let failure = Failure::of(sent, false);
        let fields = Json::Object(Failure::fields(failure));
        assert_eq!(
            fields,
            json!({ "error_kind": "may_have_arrived", "error_status": 504, "may_send_twice": true })
        );
        assert_eq!(Failure::from_json(&fields), failure);
        assert_eq!(
            Json::Object(Failure::fields(Failure::of(sent, true))),
            json!({ "error_kind": "may_have_arrived", "error_status": 504 }),
            "the step says a repeat does no harm"
        );
        assert_eq!(
            Json::Object(Failure::fields(None)),
            json!({ "error_kind": "failed" })
        );
        assert_eq!(Failure::from_json(&json!({ "error_kind": "failed" })), None);
        let words = said(sent, "no answer in time".to_owned(), true);
        assert_eq!(
            words,
            "no answer in time - the request was sent and may have arrived, so it was not sent again"
        );
        assert_eq!(said(sent, words.clone(), true), words, "said once");
        assert_eq!(
            said(sent, "no answer in time".to_owned(), false),
            "no answer in time - the request was sent and may have arrived"
        );
        let read = Some(Sent {
            delivery: Delivery::MayHaveArrived(None),
            repeatable: true,
        });
        assert_eq!(
            said(read, "no answer in time".to_owned(), false),
            "no answer in time"
        );
    }
}
