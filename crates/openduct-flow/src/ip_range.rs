// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Addresses and ranges of them, as a webhook's `allow_from:` and an installation's trusted proxies name them: one
//! IPv4 or IPv6 address (`203.0.113.7`, `2001:db8::1`), or a range in CIDR form (`198.51.100.0/24`,
//! `2001:db8:1200::/40`). An IPv4 address written inside IPv6 (`::ffff:203.0.113.7`) is the IPv4 one, on either side.

use std::fmt;
use std::net::IpAddr;

use serde_json::Value as Json;

/// The most addresses and ranges a webhook's `allow_from:` lists.
pub const MAX_ALLOW_FROM: usize = 100;

/// One address, or a range of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpRange {
    /// The range's first address (its bits past the prefix cleared).
    first: IpAddr,
    prefix: u8,
}

impl IpRange {
    /// `203.0.113.7`, `198.51.100.0/24`, `2001:db8::/32`; spaces around it are left out.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let wrong = || {
            format!(
                "{text:?} is not an address or a range of them, as 203.0.113.7, 198.51.100.0/24 or 2001:db8::/32"
            )
        };
        let (address, prefix) = match text.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (text, None),
        };
        let address = address.parse::<IpAddr>().map_err(|_| wrong())?.to_canonical();
        let most = if address.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            None => most,
            Some(p) => {
                let p: u8 = p.parse().map_err(|_| wrong())?;
                if p > most {
                    return Err(format!(
                        "{text:?}: /{p} is longer than an {} address (/{most})",
                        if most == 32 { "IPv4" } else { "IPv6" }
                    ));
                }
                p
            }
        };
        Ok(Self {
            first: masked(address, prefix),
            prefix,
        })
    }

    /// Whether `address` is this one, or in this range.
    #[must_use]
    pub fn contains(&self, address: IpAddr) -> bool {
        let address = address.to_canonical();
        address.is_ipv4() == self.first.is_ipv4() && masked(address, self.prefix) == self.first
    }
}

impl fmt::Display for IpRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let most = if self.first.is_ipv4() { 32 } else { 128 };
        if self.prefix == most {
            write!(f, "{}", self.first)
        } else {
            write!(f, "{}/{}", self.first, self.prefix)
        }
    }
}

/// `address` with its bits past `prefix` cleared.
fn masked(address: IpAddr, prefix: u8) -> IpAddr {
    match address {
        IpAddr::V4(a) => {
            let mask = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
            IpAddr::from((u32::from(a) & mask).to_be_bytes())
        }
        IpAddr::V6(a) => {
            let mask = u128::MAX.checked_shl(128 - u32::from(prefix)).unwrap_or(0);
            IpAddr::from((u128::from(a) & mask).to_be_bytes())
        }
    }
}

/// Whether any of `ranges` holds `address`.
#[must_use]
pub fn any_contains(ranges: &[IpRange], address: IpAddr) -> bool {
    ranges.iter().any(|r| r.contains(address))
}

/// A list of addresses and ranges as a workflow gives it: a list, or one text of them separated by commas or
/// spaces; none when it is missing or empty. At most [`MAX_ALLOW_FROM`].
pub(crate) fn list(value: Option<&Json>, at: &str) -> Result<Vec<IpRange>, String> {
    let texts: Vec<String> = match value {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::String(s)) => s
            .split([',', ' ', '\n'])
            .filter(|t| !t.trim().is_empty())
            .map(str::to_owned)
            .collect(),
        Some(Json::Array(items)) => items
            .iter()
            .map(|i| {
                i.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{at}: each an address or a range, as text"))
            })
            .collect::<Result<_, _>>()?,
        Some(_) => {
            return Err(format!(
                "{at}: a list of addresses and ranges, as [203.0.113.7, 198.51.100.0/24]"
            ));
        }
    };
    if texts.len() > MAX_ALLOW_FROM {
        return Err(format!(
            "{at}: at most {MAX_ALLOW_FROM} addresses and ranges (a range holds many: 198.51.100.0/24)"
        ));
    }
    texts
        .iter()
        .map(|t| IpRange::parse(t).map_err(|e| format!("{at}: {e}")))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn an_address_and_a_range_of_ipv4() {
        let one = IpRange::parse(" 203.0.113.7 ").unwrap();
        assert!(one.contains(ip("203.0.113.7")));
        assert!(!one.contains(ip("203.0.113.8")));
        assert_eq!(one.to_string(), "203.0.113.7");
        let range = IpRange::parse("198.51.100.0/24").unwrap();
        assert!(range.contains(ip("198.51.100.0")) && range.contains(ip("198.51.100.255")));
        assert!(!range.contains(ip("198.51.101.0")) && !range.contains(ip("198.51.99.255")));
        // Bits past the prefix are cleared: the range is the one they fall in.
        assert_eq!(IpRange::parse("198.51.100.77/24").unwrap(), range);
        assert_eq!(IpRange::parse("10.1.2.3/8").unwrap().to_string(), "10.0.0.0/8");
        let all = IpRange::parse("0.0.0.0/0").unwrap();
        assert!(all.contains(ip("1.2.3.4")) && all.contains(ip("255.255.255.255")));
        assert!(
            !all.contains(ip("2001:db8::1")),
            "IPv4's every address holds no IPv6 one"
        );
        assert!(
            IpRange::parse("203.0.113.7/32")
                .unwrap()
                .contains(ip("203.0.113.7"))
        );
        let odd = IpRange::parse("203.0.113.6/31").unwrap();
        assert!(odd.contains(ip("203.0.113.7")) && !odd.contains(ip("203.0.113.8")));
    }

    #[test]
    fn an_address_and_a_range_of_ipv6_and_ipv4_written_inside_it() {
        let range = IpRange::parse("2001:db8:1200::/40").unwrap();
        assert!(range.contains(ip("2001:db8:12ff:ffff::1")));
        assert!(!range.contains(ip("2001:db8:1300::1")));
        assert_eq!(range.to_string(), "2001:db8:1200::/40");
        let one = IpRange::parse("2001:db8::1").unwrap();
        assert!(one.contains(ip("2001:db8:0:0:0:0:0:1")) && !one.contains(ip("2001:db8::2")));
        assert!(IpRange::parse("::/0").unwrap().contains(ip("fe80::1")));
        assert!(
            IpRange::parse("2001:db8::/128")
                .unwrap()
                .contains(ip("2001:db8::"))
        );
        // A caller reaching a server listening on IPv6 comes as ::ffff:a.b.c.d: it is the IPv4 address.
        let v4 = IpRange::parse("203.0.113.0/24").unwrap();
        assert!(v4.contains(ip("::ffff:203.0.113.9")));
        assert_eq!(
            IpRange::parse("::ffff:203.0.113.9").unwrap().to_string(),
            "203.0.113.9"
        );
        assert!(!v4.contains(ip("2001:db8::cb00:7109")));
    }

    #[test]
    fn what_is_not_an_address_or_a_range_is_said() {
        for (text, said) in [
            ("203.0.113", "is not an address"),
            ("203.0.113.7/", "is not an address"),
            ("203.0.113.7/x", "is not an address"),
            ("203.0.113.7/33", "longer than an IPv4 address (/32)"),
            ("2001:db8::/129", "longer than an IPv6 address (/128)"),
            ("fe80::1%eth0", "is not an address"),
            ("example.com", "is not an address"),
            ("", "is not an address"),
            ("1.2.3.4/-1", "is not an address"),
        ] {
            let e = IpRange::parse(text).unwrap_err();
            assert!(e.contains(said), "{text}: {e}");
        }
    }

    #[test]
    fn a_list_as_a_workflow_gives_it() {
        let got = list(Some(&json!(["203.0.113.7", "2001:db8::/32"])), "allow_from").unwrap();
        assert_eq!(got.len(), 2);
        assert!(any_contains(&got, ip("2001:db8:5::1")) && !any_contains(&got, ip("203.0.113.8")));
        assert_eq!(
            list(Some(&json!("203.0.113.7, 198.51.100.0/24")), "a")
                .unwrap()
                .len(),
            2
        );
        assert!(list(None, "a").unwrap().is_empty());
        assert!(list(Some(&json!([])), "a").unwrap().is_empty());
        assert!(list(Some(&json!("")), "a").unwrap().is_empty());
        let many: Vec<String> = (0..=MAX_ALLOW_FROM).map(|i| format!("10.0.{i}.1")).collect();
        assert!(list(Some(&json!(many)), "a").unwrap_err().contains("at most 100"));
        let hundred: Vec<String> = (0..MAX_ALLOW_FROM).map(|i| format!("10.0.{i}.1")).collect();
        assert_eq!(list(Some(&json!(hundred)), "a").unwrap().len(), 100);
        assert!(list(Some(&json!([1])), "a").unwrap_err().contains("as text"));
        assert!(
            list(Some(&json!({"a": 1})), "a")
                .unwrap_err()
                .contains("a list of addresses")
        );
        let e = list(Some(&json!(["203.0.113.7", "nope"])), "allow_from").unwrap_err();
        assert!(e.starts_with("allow_from: \"nope\""), "{e}");
    }
}
