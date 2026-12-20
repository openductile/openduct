// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run a request waits for, made on a task of its own - as the queue makes its runs. A workflow that runs another
//! goes deep, and in a debug build, under the HTTP server's own frames, it overflowed the worker's stack and took the
//! whole studio down (Test, Preview, Run here, kept cases); on a task of its own it has the worker's stack to itself.

use std::future::Future;

/// `work` on a task of its own, and what it gave - or, when it did not finish (it panicked), why.
pub(crate) async fn apart<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    tokio::spawn(work)
        .await
        .map_err(|e| format!("the run stopped before it ended: {e}"))
}
