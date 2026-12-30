// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What became of each request the effects send ([`crate::delivery`]), said as it ends: not sent, answered, or sent
//! whole and then no answer that settles it.
//!
//! Whether a request left whole is known by its body. A large one is handed to the connection piece by piece, and one
//! that broke before its last piece was taken did not leave whole: nothing was done with it. A small one is taken at
//! once, before a byte of it is written, so a request that breaks once its connection is made counts as sent whole -
//! it may have arrived. (A body handed over in pieces cannot be sent a second time by the client itself: a redirect
//! that keeps the method, a 307 or a 308, is then the step's answer.)

use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use bytes::Bytes;
use http_body::{Frame, SizeHint};

use crate::delivery::{Delivery, Sent};

/// A body larger than this is handed over in pieces: past what the connection takes into its buffer at once.
const IN_PIECES: usize = 1024 * 1024;
/// The size of each piece.
const PIECE: usize = 64 * 1024;

/// A request's body handed over piece by piece, saying when its last piece was taken.
#[derive(Debug)]
struct Pieces {
    bytes: Bytes,
    at: usize,
    all_taken: Arc<AtomicBool>,
}

impl http_body::Body for Pieces {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        let len = self.bytes.len();
        if self.at >= len {
            self.all_taken.store(true, Ordering::SeqCst);
            return Poll::Ready(None);
        }
        let end = self.at.saturating_add(PIECE).min(len);
        let piece = self.bytes.slice(self.at..end);
        self.at = end;
        if end >= len {
            self.all_taken.store(true, Ordering::SeqCst);
        }
        Poll::Ready(Some(Ok(Frame::data(piece))))
    }

    fn is_end_stream(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(u64::try_from(self.bytes.len().saturating_sub(self.at)).unwrap_or(u64::MAX))
    }
}

/// How a request is known to have left whole.
#[derive(Debug, Clone, Default)]
pub(super) struct Whole(Option<Arc<AtomicBool>>);

impl Whole {
    /// Whether its last byte was handed over: always, but for a large body whose last piece was not taken.
    fn handed_over(&self) -> bool {
        self.0.as_ref().is_none_or(|taken| taken.load(Ordering::SeqCst))
    }
}

/// `bytes` as a request's body: a large one in pieces, the second value saying when its last piece was taken.
pub(super) fn body(bytes: Vec<u8>) -> (reqwest::Body, Whole) {
    if bytes.len() <= IN_PIECES {
        return (reqwest::Body::from(bytes), Whole::default());
    }
    let all_taken = Arc::new(AtomicBool::new(false));
    let pieces = Pieces {
        bytes: Bytes::from(bytes),
        at: 0,
        all_taken: Arc::clone(&all_taken),
    };
    (reqwest::Body::wrap(pieces), Whole(Some(all_taken)))
}

/// What became of a request that failed with `e` before its answer came. A connection never made (its name, a
/// refusal, its TLS handshake, its time to connect), a redirect not followed, and a request that broke before it left
/// whole were not sent; any other may have arrived.
pub(super) fn failed(e: &reqwest::Error, whole: &Whole) -> Delivery {
    if e.is_connect() || e.is_builder() || e.is_redirect() || !whole.handed_over() {
        Delivery::NotSent
    } else {
        Delivery::MayHaveArrived(None)
    }
}

/// Says what a request, sent with `method` (`read`: it only reads), came to.
pub(super) fn said(method: &str, read: bool, delivery: Delivery) {
    crate::delivery::note(Sent {
        delivery,
        repeatable: crate::delivery::repeatable(method, read),
    });
}

/// Why `url` is not sent to: it does not read as an address.
pub(super) fn not_an_address(url: &str, why: &str) -> String {
    format!("{:?} is not a URL: {why}", crate::unsaid::address(url))
}

/// Why `url` is not sent to: it is of another kind.
pub(super) fn not_http(url: &str) -> String {
    format!("{:?}: only http and https addresses", crate::unsaid::address(url))
}

/// A request's failure, with each of its causes, as a step's error says it: its address without its query, where a
/// key often is ([`crate::unsaid::address`]).
pub(super) fn describe(e: &reqwest::Error) -> String {
    let mut text = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        text = format!("{text}: {s}");
        source = s.source();
    }
    if let Some(url) = e.url() {
        text = text.replace(url.as_str(), &crate::unsaid::address(url.as_str()));
    }
    if e.is_timeout() {
        format!("no answer in time ({text})")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use http_body::Body as _;

    use super::*;

    #[test]
    fn a_large_body_goes_in_pieces_and_says_when_its_last_was_taken() {
        let all_taken = Arc::new(AtomicBool::new(false));
        let mut pieces = Pieces {
            bytes: Bytes::from(vec![7u8; PIECE * 2 + 5]),
            at: 0,
            all_taken: Arc::clone(&all_taken),
        };
        assert_eq!(pieces.size_hint().exact(), Some((PIECE * 2 + 5) as u64));
        let waker = std::task::Waker::noop();
        let mut cx = Context::from_waker(waker);
        let mut taken = 0;
        let whole = Whole(Some(Arc::clone(&all_taken)));
        while let Poll::Ready(Some(Ok(frame))) = Pin::new(&mut pieces).poll_frame(&mut cx) {
            assert!(!whole.handed_over() || taken + frame.data_ref().unwrap().len() == PIECE * 2 + 5);
            taken += frame.into_data().unwrap().len();
        }
        assert_eq!(taken, PIECE * 2 + 5);
        assert!(whole.handed_over() && pieces.is_end_stream());
        // A small body goes whole, and is handed over at once.
        let (_, small) = body(vec![1; 10]);
        assert!(small.handed_over());
        let (_, large) = body(vec![1; IN_PIECES + 1]);
        assert!(!large.handed_over());
    }
}
