// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A directory people sign in to the studio with (OpenLDAP, Active Directory, any LDAP server): the same client as
//! the `ldap` step's ([`super::conn`]), opened by the installation's own settings rather than a workspace's
//! credential. TLS from the start or StartTLS, unless those settings say otherwise; the directory may be on the
//! installation's own network, since its admin named it.
//!
//! What the studio needs of it: to sign in as its service account or as a person, telling "the name or the password
//! was not accepted" from every other failure, and to search.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::ber::Ber;
use super::conn::Conn;
use crate::apps::Credential;
use crate::storage::Places;

/// The most entries one search gives.
const MAX_ENTRIES: usize = 1_000;
/// How long the server may search, in seconds.
const SEARCH_TIME: i64 = 20;

/// Where the directory is, and how the connection is kept private.
#[derive(Clone, Default)]
pub struct Server {
    /// `ldaps://host:636` (TLS from the start) or `ldap://host:389` (StartTLS, unless `plain`).
    pub url: String,
    /// The CA (PEM) the directory's certificate is checked against; none: what the operating system trusts.
    pub ca: Option<String>,
    /// `ldap://` without StartTLS: everything, passwords too, crosses the network as it is.
    pub plain: bool,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("url", &self.url)
            .field("plain", &self.plain)
            .finish_non_exhaustive()
    }
}

impl Server {
    fn credential(&self) -> Credential {
        let mut fields = BTreeMap::new();
        fields.insert("url".to_owned(), self.url.clone());
        if self.plain {
            fields.insert("security".to_owned(), "none".to_owned());
        }
        if let Some(ca) = &self.ca {
            fields.insert("ca".to_owned(), ca.clone());
        }
        Credential {
            kind: "ldap".to_owned(),
            fields,
        }
    }

    /// Whether `url` is an address this client reaches: `ldaps://` or `ldap://`, the server alone.
    pub fn check(&self) -> Result<(), String> {
        super::conn::address(&self.credential()).map(|_| ())
    }
}

/// An entry a search found: its name, and each attribute's values as the directory keeps them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub dn: String,
    pub attributes: Vec<(String, Vec<Vec<u8>>)>,
}

impl Found {
    /// The values of attribute `name` (named in any case), as text: a value that is not text is left out.
    #[must_use]
    pub fn texts(&self, name: &str) -> Vec<String> {
        self.raw(name)
            .iter()
            .filter_map(|v| String::from_utf8(v.clone()).ok())
            .collect()
    }

    /// The first value of attribute `name` that is text and not empty.
    #[must_use]
    pub fn text(&self, name: &str) -> Option<String> {
        self.texts(name).into_iter().find(|t| !t.trim().is_empty())
    }

    /// The values of attribute `name` as they came (an `objectGUID`'s bytes).
    #[must_use]
    pub fn raw(&self, name: &str) -> Vec<Vec<u8>> {
        self.attributes
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .flat_map(|(_, values)| values.iter().cloned())
            .collect()
    }
}

/// What came of signing in.
#[derive(Debug)]
pub enum Bound {
    /// Signed in: the connection, to search on.
    Yes(Directory),
    /// The directory did not accept the name or the password (or the password was empty).
    No,
}

/// A connection to a directory, signed in.
#[derive(Debug)]
pub struct Directory {
    conn: Conn,
}

impl Directory {
    /// A connection to `server`, signed in as `dn` with `password`. A failure to reach it, or to agree on TLS, is an
    /// error; the name or the password not accepted is [`Bound::No`].
    pub async fn sign_in(server: &Server, dn: &str, password: &str) -> Result<Bound, String> {
        let places = Places {
            roots: Arc::default(),
            // The installation's admin named this directory: it may be on the installation's own network.
            allow_private: true,
        };
        let mut conn = Conn::connect(&server.credential(), &places).await?;
        let said = conn.bind_as(dn, password).await?;
        match said.code {
            0 => Ok(Bound::Yes(Self { conn })),
            49 => {
                conn.unbind().await;
                Ok(Bound::No)
            }
            _ => {
                conn.unbind().await;
                Err(super::conn::refused("signing in", &said))
            }
        }
    }

    /// A connection to `server`, signed in as no one: what the directory lets anyone read.
    pub async fn anonymous(server: &Server) -> Result<Self, String> {
        let places = Places {
            roots: Arc::default(),
            allow_private: true,
        };
        Ok(Self {
            conn: Conn::connect(&server.credential(), &places).await?,
        })
    }

    /// The entries under `base` (all under it, or `base` alone) that `filter` finds, with `attributes` (empty: all
    /// of each entry's own): at most `limit`, and at most 1,000.
    pub async fn search(
        &mut self,
        base: &str,
        whole_tree: bool,
        filter: &str,
        attributes: &[&str],
        limit: usize,
    ) -> Result<Vec<Found>, String> {
        let limit = limit.clamp(1, MAX_ENTRIES);
        let filter = super::filter::parse(filter).map_err(|e| format!("the filter {filter:?}: {e}"))?;
        let request = Ber::Constructed(
            0x63,
            vec![
                Ber::octets(base),
                Ber::enumerated(if whole_tree { 2 } else { 0 }),
                Ber::enumerated(0), // aliases never followed
                Ber::integer(i64::try_from(limit).unwrap_or(0)),
                Ber::integer(SEARCH_TIME),
                Ber::boolean(false),
                filter,
                Ber::sequence(attributes.iter().map(|a| Ber::octets(*a)).collect()),
            ],
        );
        let (entries, _, _) = self.conn.search(request, limit).await?;
        Ok(entries
            .into_iter()
            .map(|e| Found {
                dn: e.dn,
                attributes: e.attributes,
            })
            .collect())
    }

    /// Says goodbye.
    pub async fn close(self) {
        self.conn.unbind().await;
    }
}

/// `value` as a value in a filter (RFC 4515): `*`, `(`, `)`, `\` and NUL escaped, so it is only ever a value.
#[must_use]
pub fn filter_value(value: &str) -> String {
    super::filter::escape_filter(value)
}

/// Whether `filter` is a filter this client sends (its placeholders aside).
pub fn check_filter(filter: &str) -> Result<(), String> {
    super::filter::parse(filter).map(|_| ())
}
