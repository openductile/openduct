// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The address people reach the studio by, when it is worked out and not given.

use std::net::SocketAddr;

/// The address given (`--studio-url`), else the first host the studio answers to - over HTTPS behind a proxy that
/// serves it, or on the studio's own port - else the address it listens on.
pub(crate) fn public_address(
    given: Option<&str>,
    hosts: &[String],
    behind_https: bool,
    tls: bool,
    addr: SocketAddr,
) -> String {
    if let Some(url) = given.filter(|u| !u.trim().is_empty()) {
        return url.trim().trim_end_matches('/').to_owned();
    }
    let scheme = if tls { "https" } else { "http" };
    if let Some(host) = hosts.first() {
        return if behind_https {
            format!("https://{host}")
        } else {
            format!("{scheme}://{host}:{}", addr.port())
        };
    }
    if addr.ip().is_unspecified() {
        format!("{scheme}://localhost:{}", addr.port())
    } else {
        format!("{scheme}://{addr}")
    }
}
