// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Who is calling: the address a webhook's caller is known by, for the addresses a webhook allows and for counting
//! its failed sign-ins.
//!
//! It is the address the connection came from - unless that is one of the proxies the installation names as its own
//! (`--trusted-proxy`). Only then are `X-Forwarded-For` (or, when there is none, `Forwarded`) read: from the right,
//! past the installation's own proxies, to the first address that is not one of them - the one the nearest proxy of
//! ours saw. A forwarded header is never believed otherwise: anyone can send one.

use std::net::{IpAddr, SocketAddr};

use openduct_flow::ip_range::{IpRange, any_contains};

/// The most forwarded hops read, from the right.
const MAX_HOPS: usize = 32;

/// The address a call is known by: `peer`, the connection's, or - when `peer` is one of the `trusted` proxies - the
/// right-most forwarded address that is not one of them.
pub(crate) fn caller(peer: IpAddr, headers: &[(String, String)], trusted: &[IpRange]) -> IpAddr {
    let peer = peer.to_canonical();
    if !any_contains(trusted, peer) {
        return peer;
    }
    let mut nearest = peer;
    for hop in hops(headers).into_iter().rev().take(MAX_HOPS) {
        match hop {
            Some(ip) if any_contains(trusted, ip) => nearest = ip,
            Some(ip) => return ip,
            // A hop that names no address (`unknown`, a name of its own): nothing left of it is believed.
            None => return nearest,
        }
    }
    nearest
}

/// The forwarded hops, nearest the caller first: `X-Forwarded-For`'s, or `Forwarded`'s `for=` when there is no
/// `X-Forwarded-For`. Each an address, or none when it names none.
fn hops(headers: &[(String, String)]) -> Vec<Option<IpAddr>> {
    fn named<'a>(headers: &'a [(String, String)], name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        headers
            .iter()
            .filter(move |(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    if named(headers, "x-forwarded-for").next().is_some() {
        return named(headers, "x-forwarded-for")
            .flat_map(|v| v.split(','))
            .map(address)
            .collect();
    }
    named(headers, "forwarded")
        .flat_map(|v| v.split(','))
        .map(|element| {
            element
                .split(';')
                .find_map(|pair| {
                    let (k, v) = pair.split_once('=')?;
                    k.trim().eq_ignore_ascii_case("for").then_some(v)
                })
                .and_then(address)
        })
        .collect()
}

/// An address as a hop gives it: `203.0.113.7`, `203.0.113.7:4711`, `2001:db8::1`, `"[2001:db8::1]:4711"`.
fn address(text: &str) -> Option<IpAddr> {
    let text = text.trim().trim_matches('"');
    if let Ok(ip) = text.parse::<IpAddr>() {
        return Some(ip.to_canonical());
    }
    if let Ok(at) = text.parse::<SocketAddr>() {
        return Some(at.ip().to_canonical());
    }
    text.strip_prefix('[')
        .and_then(|t| t.strip_suffix(']'))
        .and_then(|t| t.parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn ranges(texts: &[&str]) -> Vec<IpRange> {
        texts.iter().map(|t| IpRange::parse(t).unwrap()).collect()
    }

    #[test]
    fn a_forwarded_header_is_not_believed_by_default() {
        let given = headers(&[
            ("x-forwarded-for", "198.51.100.1"),
            ("forwarded", "for=198.51.100.2"),
        ]);
        assert_eq!(caller(ip("203.0.113.7"), &given, &[]), ip("203.0.113.7"));
        // Nor from a peer that is not a proxy the installation names.
        let ours = ranges(&["10.0.0.0/8"]);
        assert_eq!(caller(ip("203.0.113.7"), &given, &ours), ip("203.0.113.7"));
        // A caller on IPv4 reaching a server on IPv6 is its IPv4 address.
        assert_eq!(caller(ip("::ffff:203.0.113.7"), &[], &[]), ip("203.0.113.7"));
    }

    #[test]
    fn behind_a_named_proxy_the_right_most_address_that_is_not_ours() {
        let ours = ranges(&["10.0.0.0/8", "2001:db8:ffff::/48"]);
        // The caller wrote its own X-Forwarded-For; our proxies added the address each saw.
        let given = headers(&[("x-forwarded-for", "1.1.1.1, 198.51.100.9, 10.0.0.5")]);
        assert_eq!(caller(ip("10.0.0.6"), &given, &ours), ip("198.51.100.9"));
        // Several headers are one list, in order.
        let split = headers(&[
            ("x-forwarded-for", "1.1.1.1"),
            ("x-forwarded-for", "198.51.100.9:5050"),
        ]);
        assert_eq!(caller(ip("10.0.0.6"), &split, &ours), ip("198.51.100.9"));
        // IPv6, with and without its port.
        let v6 = headers(&[("x-forwarded-for", "2001:db8:1::7, [2001:db8:ffff::2]:443")]);
        assert_eq!(caller(ip("2001:db8:ffff::1"), &v6, &ours), ip("2001:db8:1::7"));
        // Every hop ours: the farthest of them.
        let inside = headers(&[("x-forwarded-for", "10.0.0.2, 10.0.0.3")]);
        assert_eq!(caller(ip("10.0.0.6"), &inside, &ours), ip("10.0.0.2"));
        // No header: the proxy itself.
        assert_eq!(caller(ip("10.0.0.6"), &[], &ours), ip("10.0.0.6"));
        // A hop that is no address: nothing left of it believed.
        let unknown = headers(&[("x-forwarded-for", "198.51.100.9, unknown, 10.0.0.5")]);
        assert_eq!(caller(ip("10.0.0.6"), &unknown, &ours), ip("10.0.0.5"));
    }

    #[test]
    fn forwarded_is_read_when_there_is_no_x_forwarded_for() {
        let ours = ranges(&["10.0.0.0/8"]);
        let given = headers(&[(
            "forwarded",
            "for=1.1.1.1;proto=https, For=\"[2001:db8:cafe::17]:4711\";by=10.0.0.5, for=10.0.0.4",
        )]);
        assert_eq!(caller(ip("10.0.0.6"), &given, &ours), ip("2001:db8:cafe::17"));
        let hidden = headers(&[("forwarded", "for=_hidden, for=10.0.0.4")]);
        assert_eq!(caller(ip("10.0.0.6"), &hidden, &ours), ip("10.0.0.4"));
        // X-Forwarded-For first, when both came.
        let both = headers(&[
            ("forwarded", "for=198.51.100.2"),
            ("x-forwarded-for", "198.51.100.1"),
        ]);
        assert_eq!(caller(ip("10.0.0.6"), &both, &ours), ip("198.51.100.1"));
    }
}
