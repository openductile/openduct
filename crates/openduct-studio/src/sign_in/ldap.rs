// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Signing in with a directory: OpenLDAP, Active Directory, or any LDAP server.
//!
//! 1. The service account (`bind_dn`, its password in `bind_password_file`; or no one, where the directory lets
//!    anyone search) looks the person up: `user_filter` under `user_base`, the name typed escaped as a value (RFC
//!    4515), so it is only ever a value. Exactly one entry must be found.
//! 2. A connection of its own signs in as that entry with the password typed: the directory checks the password. An
//!    empty password is never sent (a directory takes it as signing in as no one, and says it worked).
//! 3. The service account reads the person's groups: on Active Directory every group they are in, nested ones
//!    included (`member:1.2.840.113556.1.4.1941:=`, the rule that follows the chain); elsewhere the groups that name
//!    them as a `member` or `uniqueMember`, and the groups those are in, ten levels deep.
//!
//! TLS from the start (`ldaps://`) or StartTLS (`ldap://`) always; plain LDAP, which sends the password as it is,
//! only with `insecure_plain_ldap: true`. A wrong name and a wrong password are answered alike, after the same time.

use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use openduct_flow::ldap::directory::{self, Bound, Found, Server};
use serde::Deserialize;
use serde_json::Value;

use super::access::{Groups, Identity, Refused};
use super::settings::{Secret, secret_file, text_file, typed};

/// What a wrong name or password is told.
pub(crate) const WRONG: &str = "the user name or the password is wrong";
/// What a person is told when the directory cannot be asked.
const UNAVAILABLE: &str =
    "the directory cannot be reached now: try again in a minute, or ask your administrator";
/// How deep groups in groups are followed, and the most groups read.
const NESTING: usize = 10;
const MAX_GROUPS: usize = 1_000;
/// The longest name typed.
const MAX_NAME: usize = 256;

/// Active Directory's: a person (not a computer), by account name or user principal name, not disabled.
const AD_USERS: &str = "(&(objectCategory=person)(objectClass=user)(|(sAMAccountName={username})\
                        (userPrincipalName={username}))(!(userAccountControl:1.2.840.113556.1.4.803:=2)))";
/// Every group a person is in on Active Directory, nested ones included.
const AD_GROUPS: &str = "(member:1.2.840.113556.1.4.1941:={dn})";
const LDAP_USERS: &str = "(&(objectClass=inetOrgPerson)(uid={username}))";
const LDAP_GROUPS: &str = "(|(&(objectClass=groupOfNames)(member={dn}))(&(objectClass=groupOfUniqueNames)\
                           (uniqueMember={dn})))";

/// A future the directory's seam gives.
pub(crate) type Asked<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// The directory as signing in uses it: what the tests stand in for.
pub(crate) trait Reach: Send + Sync + Debug {
    /// Signed in as `dn` with `password` (`None`: the name or the password was not accepted); no `dn`: as no one.
    fn open<'a>(&'a self, dn: Option<&'a str>, password: &'a str) -> Asked<'a, Option<Box<dyn Session>>>;
}

/// A connection, signed in.
pub(crate) trait Session: Send {
    fn search<'a>(
        &'a mut self,
        base: &'a str,
        filter: &'a str,
        attributes: &'a [&'a str],
        limit: usize,
    ) -> Asked<'a, Vec<Found>>;
    fn close(self: Box<Self>) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

/// The directory itself, over the LDAP client.
#[derive(Debug)]
struct Real(Server);

struct Open(directory::Directory);

impl Reach for Real {
    fn open<'a>(&'a self, dn: Option<&'a str>, password: &'a str) -> Asked<'a, Option<Box<dyn Session>>> {
        Box::pin(async move {
            let found = match dn {
                Some(dn) => match directory::Directory::sign_in(&self.0, dn, password).await? {
                    Bound::Yes(d) => Some(d),
                    Bound::No => None,
                },
                None => Some(directory::Directory::anonymous(&self.0).await?),
            };
            Ok(found.map(|d| Box::new(Open(d)) as Box<dyn Session>))
        })
    }
}

impl Session for Open {
    fn search<'a>(
        &'a mut self,
        base: &'a str,
        filter: &'a str,
        attributes: &'a [&'a str],
        limit: usize,
    ) -> Asked<'a, Vec<Found>> {
        Box::pin(self.0.search(base, true, filter, attributes, limit))
    }

    fn close(self: Box<Self>) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(self.0.close())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    url: String,
    #[serde(default)]
    ca_file: Option<String>,
    #[serde(default)]
    insecure_plain_ldap: bool,
    #[serde(default)]
    bind_dn: Option<String>,
    #[serde(default)]
    bind_password_file: Option<String>,
    #[serde(default)]
    directory: Option<String>,
    user_base: String,
    #[serde(default)]
    user_filter: Option<String>,
    #[serde(default)]
    group_base: Option<String>,
    #[serde(default)]
    group_filter: Option<String>,
    #[serde(default)]
    nested_groups: Option<bool>,
    #[serde(default)]
    email_attribute: Option<String>,
    #[serde(default)]
    name_attribute: Option<String>,
}

/// A directory people sign in with.
#[derive(Debug)]
pub(crate) struct Ldap {
    reach: Arc<dyn Reach>,
    plain: bool,
    service: Option<(String, Secret)>,
    active_directory: bool,
    user_base: String,
    user_filter: String,
    group_base: String,
    group_filter: String,
    nested: bool,
    email_attribute: String,
    name_attribute: String,
}

/// `template` with `{name}` given `value`, escaped as a filter's value.
fn fill(template: &str, name: &str, value: &str) -> String {
    template.replace(&format!("{{{name}}}"), &directory::filter_value(value))
}

impl Ldap {
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let raw: Raw = typed(value)?;
        let url = raw.url.trim().to_owned();
        if raw.insecure_plain_ldap && !url.starts_with("ldap://") {
            return Err("insecure_plain_ldap: only for an ldap:// address".to_owned());
        }
        let ca = raw
            .ca_file
            .as_deref()
            .map(|f| text_file(f, "ca_file"))
            .transpose()?;
        let plain = raw.insecure_plain_ldap;
        let server = Server { url, ca, plain };
        server.check().map_err(|e| format!("url: {e}"))?;
        let service =
            match (raw.bind_dn.as_deref().map(str::trim), &raw.bind_password_file) {
                (Some(dn), Some(file)) if !dn.is_empty() => {
                    Some((dn.to_owned(), secret_file(file, "bind_password_file")?))
                }
                (None, None) => None,
                _ => return Err(
                    "bind_dn and bind_password_file go together: the service account that looks people up"
                        .to_owned(),
                ),
            };
        let active_directory = match raw.directory.as_deref().map(str::trim) {
            None | Some("ldap" | "openldap") => false,
            Some("active-directory") => true,
            Some(other) => return Err(format!("directory: active-directory or ldap - not {other:?}")),
        };
        let user_base = raw.user_base.trim().to_owned();
        if user_base.is_empty() {
            return Err("user_base: where people are, as dc=example,dc=com".to_owned());
        }
        let user_filter = raw
            .user_filter
            .unwrap_or_else(|| if active_directory { AD_USERS } else { LDAP_USERS }.to_owned());
        let group_filter = raw
            .group_filter
            .unwrap_or_else(|| if active_directory { AD_GROUPS } else { LDAP_GROUPS }.to_owned());
        for (filter, placeholder, what) in [
            (&user_filter, "username", "user_filter"),
            (&group_filter, "dn", "group_filter"),
        ] {
            if !filter.contains(&format!("{{{placeholder}}}")) {
                return Err(format!(
                    "{what}: a filter with {{{placeholder}}} where the value goes"
                ));
            }
            directory::check_filter(&fill(filter, placeholder, "x")).map_err(|e| format!("{what}: {e}"))?;
        }
        let attribute = |given: Option<String>, default: &str, what: &str| -> Result<String, String> {
            let a = given.unwrap_or_else(|| default.to_owned());
            if a.is_empty() || a.len() > 128 || !a.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return Err(format!("{what}: an attribute's name"));
            }
            Ok(a)
        };
        Ok(Self {
            reach: Arc::new(Real(server)),
            plain,
            service,
            active_directory,
            group_base: raw
                .group_base
                .map(|g| g.trim().to_owned())
                .filter(|g| !g.is_empty())
                .unwrap_or_else(|| user_base.clone()),
            user_base,
            user_filter,
            group_filter,
            nested: raw.nested_groups.unwrap_or(!active_directory),
            email_attribute: attribute(raw.email_attribute, "mail", "email_attribute")?,
            name_attribute: attribute(
                raw.name_attribute,
                if active_directory { "displayName" } else { "cn" },
                "name_attribute",
            )?,
        })
    }

    /// Whether passwords cross the network to the directory unencrypted (`insecure_plain_ldap`).
    pub(crate) fn plain(&self) -> bool {
        self.plain
    }

    #[cfg(test)]
    pub(crate) fn with_reach(mut self, reach: Arc<dyn Reach>) -> Self {
        self.reach = reach;
        self
    }

    /// Who `username` is, if `password` is theirs.
    pub(crate) async fn sign_in(&self, username: &str, password: &str) -> Result<Identity, Refused> {
        let wrong = |detail: &str| Refused::new(WRONG, detail);
        let username = username.trim();
        // Active Directory: DOMAIN\name is the name.
        let username = match username.split_once('\\') {
            Some((_, name)) if self.active_directory => name,
            _ => username,
        };
        if username.is_empty()
            || username.chars().count() > MAX_NAME
            || username.chars().any(char::is_control)
            || password.is_empty()
            || password.chars().count() > crate::auth::MAX_PASSWORD
        {
            return Err(wrong("an empty or unusable name or password"));
        }
        let unavailable = |detail: String| Refused::new(UNAVAILABLE, detail);
        let (dn, password_of_service) = match &self.service {
            Some((dn, secret)) => (Some(dn.as_str()), secret.reveal()),
            None => (None, ""),
        };
        let mut service = self
            .reach
            .open(dn, password_of_service)
            .await
            .map_err(|e| unavailable(format!("the service account could not sign in: {e}")))?
            .ok_or_else(|| {
                unavailable("the directory did not accept the service account's name or password".to_owned())
            })?;
        let looked = self.look_up(service.as_mut(), username, password).await;
        service.close().await;
        looked
    }

    async fn look_up(
        &self,
        service: &mut dyn Session,
        username: &str,
        password: &str,
    ) -> Result<Identity, Refused> {
        let unavailable = |detail: String| Refused::new(UNAVAILABLE, detail);
        let attributes: Vec<&str> = [
            self.email_attribute.as_str(),
            self.name_attribute.as_str(),
            "cn",
            "uid",
            "mail",
            "userPrincipalName",
            "memberOf",
            "objectGUID",
            "entryUUID",
        ]
        .into_iter()
        .collect();
        let filter = fill(&self.user_filter, "username", username);
        let found = service
            .search(&self.user_base, &filter, &attributes, 2)
            .await
            .map_err(|e| unavailable(format!("looking the person up: {e}")))?;
        let entry = match found.as_slice() {
            [one] => one.clone(),
            [] => return Err(Refused::new(WRONG, "no entry has that name")),
            _ => {
                return Err(Refused::new(
                    WRONG,
                    "more than one entry has that name: user_filter must find one",
                ));
            }
        };
        // The password is checked by the directory, on a connection of its own, as the person.
        match self.reach.open(Some(&entry.dn), password).await {
            Ok(Some(session)) => session.close().await,
            Ok(None) => return Err(Refused::new(WRONG, "the directory did not accept the password")),
            Err(e) => return Err(unavailable(format!("signing in as the person: {e}"))),
        }
        let groups = self
            .groups(service, &entry)
            .await
            .map_err(|e| unavailable(format!("reading the person's groups: {e}")))?;
        let mut email = entry.text(&self.email_attribute);
        if email.is_none() && self.active_directory {
            email = entry.text("userPrincipalName");
        }
        let name = entry
            .text(&self.name_attribute)
            .or_else(|| entry.text("cn"))
            .unwrap_or_default();
        let subject = entry
            .raw("objectGUID")
            .first()
            .filter(|g| g.len() == 16)
            .map(|g| g.iter().map(|b| format!("{b:02x}")).collect::<String>())
            .or_else(|| entry.text("entryUUID"))
            .unwrap_or_else(|| entry.dn.to_lowercase());
        Ok(Identity {
            subject,
            email: email.unwrap_or_default().to_lowercase(),
            // The organisation's own directory: its addresses are its own.
            email_trusted: true,
            name,
            groups: Groups::Known(groups),
            name_id: None,
            session: None,
        })
    }

    /// The groups `entry` is in: each group's name (its first RDN's value) and its DN, in small letters.
    async fn groups(&self, service: &mut dyn Session, entry: &Found) -> Result<Vec<String>, String> {
        let mut dns: Vec<String> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut add = |found: &Found, dns: &mut Vec<String>| {
            let dn = found.dn.to_lowercase();
            if !dns.contains(&dn) {
                if let Some(cn) = found.text("cn").or_else(|| first_value(&found.dn)) {
                    names.push(cn.to_lowercase());
                }
                dns.push(dn);
                true
            } else {
                false
            }
        };
        if !self.active_directory {
            for dn in entry.texts("memberOf") {
                let found = Found {
                    dn,
                    attributes: Vec::new(),
                };
                add(&found, &mut dns);
            }
        }
        let mut next = vec![entry.dn.clone()];
        let depth = if self.active_directory || !self.nested {
            1
        } else {
            NESTING
        };
        for _ in 0..depth {
            let mut found_now = Vec::new();
            for member in &next {
                let filter = fill(&self.group_filter, "dn", member);
                for group in service
                    .search(&self.group_base, &filter, &["cn"], MAX_GROUPS)
                    .await?
                {
                    if dns.len() >= MAX_GROUPS {
                        break;
                    }
                    if add(&group, &mut dns) {
                        found_now.push(group.dn.clone());
                    }
                }
            }
            if found_now.is_empty() {
                break;
            }
            next = found_now;
        }
        names.extend(dns);
        names.sort();
        names.dedup();
        Ok(names)
    }
}

/// The value of a DN's first RDN: `Engineering` of `cn=Engineering,ou=groups,dc=example,dc=com`.
fn first_value(dn: &str) -> Option<String> {
    let mut value = String::new();
    let mut escaped = false;
    let mut started = false;
    for c in dn.chars() {
        if escaped {
            value.push(c);
            escaped = false;
            continue;
        }
        match c {
            '\\' if started => escaped = true,
            '=' if !started => started = true,
            ',' | '+' if started => break,
            c if started => value.push(c),
            _ => {}
        }
    }
    let value = value.trim().to_owned();
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
#[path = "ldap_tests.rs"]
mod tests;
