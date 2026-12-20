// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Signing in with a directory, against one that answers as written here: the person looked up by the service
//! account, the password checked by a sign-in as the person, groups (nested ones too), Active Directory's names, a
//! name that tries to change the filter, an empty password, a wrong one, and settings that would send passwords in
//! the clear.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::sync::Mutex;

use serde_json::json;

use super::*;

const SERVICE: &str = "cn=openduct,ou=services,dc=example,dc=com";
const SERVICE_PASSWORD: &str = "service-secret";

/// A directory that answers searches by their exact filter, and sign-ins by its passwords.
#[derive(Debug, Default)]
struct Written {
    /// (base, filter) and what that search finds.
    searches: Vec<(String, String, Vec<Found>)>,
    passwords: Vec<(String, String)>,
    /// What was asked: `bind <dn>`, `search <filter>`.
    log: Mutex<Vec<String>>,
}

struct Open {
    dir: Arc<Written>,
}

impl Reach for Arc<Written> {
    fn open<'a>(&'a self, dn: Option<&'a str>, password: &'a str) -> Asked<'a, Option<Box<dyn Session>>> {
        Box::pin(async move {
            self.log
                .lock()
                .unwrap()
                .push(format!("bind {}", dn.unwrap_or("(anonymous)")));
            let ok = match dn {
                None => true,
                Some(dn) => self
                    .passwords
                    .iter()
                    .any(|(d, p)| d == dn && p == password && !p.is_empty()),
            };
            Ok(ok.then(|| {
                Box::new(Open {
                    dir: Arc::clone(self),
                }) as Box<dyn Session>
            }))
        })
    }
}

impl Session for Open {
    fn search<'a>(
        &'a mut self,
        base: &'a str,
        filter: &'a str,
        _: &'a [&'a str],
        _: usize,
    ) -> Asked<'a, Vec<Found>> {
        Box::pin(async move {
            self.dir.log.lock().unwrap().push(format!("search {filter}"));
            Ok(self
                .dir
                .searches
                .iter()
                .filter(|(b, f, _)| b == base && f == filter)
                .flat_map(|(_, _, found)| found.clone())
                .collect())
        })
    }

    fn close(self: Box<Self>) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async {})
    }
}

fn entry(dn: &str, attributes: &[(&str, &[&str])]) -> Found {
    Found {
        dn: dn.to_owned(),
        attributes: attributes
            .iter()
            .map(|(n, vs)| {
                (
                    (*n).to_owned(),
                    vs.iter().map(|v| v.as_bytes().to_vec()).collect(),
                )
            })
            .collect(),
    }
}

fn settings(dir: &std::path::Path, extra: Value) -> Value {
    let secret = dir.join("bind");
    std::fs::write(&secret, SERVICE_PASSWORD).unwrap();
    let mut v = json!({
        "url": "ldaps://ldap.example.com",
        "bind_dn": SERVICE,
        "bind_password_file": secret.to_str().unwrap(),
        "user_base": "dc=example,dc=com",
    });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

const ANN: &str = "uid=ann,ou=people,dc=example,dc=com";
const ENGINEERING: &str = "cn=Engineering,ou=groups,dc=example,dc=com";
const STAFF: &str = "cn=Staff,ou=groups,dc=example,dc=com";

fn openldap() -> Arc<Written> {
    let group_filter = |dn: &str| {
        format!(
            "(|(&(objectClass=groupOfNames)(member={dn}))(&(objectClass=groupOfUniqueNames)(uniqueMember={dn})))"
        )
    };
    Arc::new(Written {
        searches: vec![
            (
                "dc=example,dc=com".to_owned(),
                "(&(objectClass=inetOrgPerson)(uid=ann))".to_owned(),
                vec![entry(
                    ANN,
                    &[
                        ("mail", &["Ann@Example.com"]),
                        ("cn", &["Ann Lee"]),
                        ("entryUUID", &["e-1"]),
                    ],
                )],
            ),
            (
                "dc=example,dc=com".to_owned(),
                group_filter(ANN),
                vec![entry(ENGINEERING, &[("cn", &["Engineering"])])],
            ),
            // Engineering is in Staff: a nested group.
            (
                "dc=example,dc=com".to_owned(),
                group_filter(ENGINEERING),
                vec![entry(STAFF, &[("cn", &["Staff"])])],
            ),
        ],
        passwords: vec![
            (SERVICE.to_owned(), SERVICE_PASSWORD.to_owned()),
            (ANN.to_owned(), "ann's password".to_owned()),
        ],
        log: Mutex::default(),
    })
}

#[tokio::test]
async fn a_person_signs_in_with_their_directory_password() {
    let dir = tempfile::tempdir().unwrap();
    let written = openldap();
    let ldap = Ldap::read(&settings(dir.path(), json!({})))
        .unwrap()
        .with_reach(Arc::new(Arc::clone(&written)));
    let person = ldap.sign_in("ann", "ann's password").await.unwrap();
    assert_eq!(person.subject, "e-1");
    assert_eq!(
        (person.email.as_str(), person.email_trusted),
        ("ann@example.com", true)
    );
    assert_eq!(person.name, "Ann Lee");
    let Groups::Known(groups) = &person.groups else {
        panic!("groups known")
    };
    for g in [
        "engineering",
        "staff",
        &ENGINEERING.to_lowercase(),
        &STAFF.to_lowercase(),
    ] {
        assert!(groups.iter().any(|x| x == g), "{g} in {groups:?}");
    }
    let log = written.log.lock().unwrap().clone();
    assert_eq!(
        log[0],
        format!("bind {SERVICE}"),
        "the service account looks the person up"
    );
    assert!(
        log.contains(&format!("bind {ANN}")),
        "the password is checked by the directory, as the person"
    );

    // A wrong password, an unknown name, an empty password: one answer.
    for (name, password) in [
        ("ann", "wrong"),
        ("bob", "ann's password"),
        ("ann", ""),
        ("", "x"),
    ] {
        let why = ldap.sign_in(name, password).await.unwrap_err();
        assert_eq!(why.words, WRONG, "{name}/{password}");
    }
    // A name that would change the filter is only ever a name.
    written.log.lock().unwrap().clear();
    let why = ldap.sign_in("*)(uid=*", "x").await.unwrap_err();
    assert_eq!(why.words, WRONG);
    let log = written.log.lock().unwrap().clone();
    assert!(
        log.contains(&"search (&(objectClass=inetOrgPerson)(uid=\\2a\\29\\28uid=\\2a))".to_owned()),
        "{log:?}"
    );
}

#[tokio::test]
async fn active_directory_names_and_nested_groups() {
    let dir = tempfile::tempdir().unwrap();
    let ann = "CN=Ann Lee,OU=People,DC=corp,DC=example,DC=com";
    let guid: Vec<u8> = (1..=16).collect();
    let written = Arc::new(Written {
        searches: vec![
            (
                "DC=corp,DC=example,DC=com".to_owned(),
                AD_USERS.replace("{username}", "ann"),
                vec![Found {
                    dn: ann.to_owned(),
                    attributes: vec![
                        (
                            "userPrincipalName".to_owned(),
                            vec![b"ann@corp.example.com".to_vec()],
                        ),
                        ("displayName".to_owned(), vec![b"Ann Lee".to_vec()]),
                        ("objectGUID".to_owned(), vec![guid.clone()]),
                    ],
                }],
            ),
            (
                "DC=corp,DC=example,DC=com".to_owned(),
                format!("(member:1.2.840.113556.1.4.1941:={})", ann),
                vec![
                    entry(
                        "CN=Engineering,OU=Groups,DC=corp,DC=example,DC=com",
                        &[("cn", &["Engineering"])],
                    ),
                    entry(
                        "CN=All Staff,OU=Groups,DC=corp,DC=example,DC=com",
                        &[("cn", &["All Staff"])],
                    ),
                ],
            ),
        ],
        passwords: vec![
            (SERVICE.to_owned(), SERVICE_PASSWORD.to_owned()),
            (ann.to_owned(), "pw".to_owned()),
        ],
        log: Mutex::default(),
    });
    let ldap = Ldap::read(&settings(
        dir.path(),
        json!({ "directory": "active-directory", "user_base": "DC=corp,DC=example,DC=com" }),
    ))
    .unwrap()
    .with_reach(Arc::new(Arc::clone(&written)));
    // CORP\ann is ann.
    let person = ldap.sign_in("CORP\\ann", "pw").await.unwrap();
    assert_eq!(person.subject, "0102030405060708090a0b0c0d0e0f10");
    assert_eq!(
        person.email, "ann@corp.example.com",
        "the user principal name, with no mail"
    );
    assert_eq!(person.name, "Ann Lee");
    let Groups::Known(groups) = &person.groups else {
        panic!("groups known")
    };
    assert!(
        groups.contains(&"engineering".to_owned()) && groups.contains(&"all staff".to_owned()),
        "{groups:?}"
    );
    // One search for every group, nested ones included: the directory follows the chain.
    let searches = written
        .log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.starts_with("search"))
        .count();
    assert_eq!(searches, 2);
}

#[tokio::test]
async fn a_directory_that_cannot_be_asked_is_said_so() {
    let dir = tempfile::tempdir().unwrap();
    let written = Arc::new(Written::default());
    let ldap = Ldap::read(&settings(dir.path(), json!({})))
        .unwrap()
        .with_reach(Arc::new(written));
    let why = ldap.sign_in("ann", "pw").await.unwrap_err();
    assert!(why.words.contains("cannot be reached"), "{why:?}");
    assert!(why.detail.contains("service account"), "{why:?}");
    assert!(!why.detail.contains(SERVICE_PASSWORD));
}

#[test]
fn settings_that_would_send_passwords_in_the_clear_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    // ldap:// is StartTLS unless said otherwise; plain LDAP only with the loudly named setting.
    assert!(
        !Ldap::read(&settings(dir.path(), json!({ "url": "ldap://ldap.example.com" })))
            .unwrap()
            .plain()
    );
    let plain = Ldap::read(&settings(
        dir.path(),
        json!({ "url": "ldap://ldap.example.com", "insecure_plain_ldap": true }),
    ))
    .unwrap();
    assert!(plain.plain());
    for (extra, says) in [
        (
            json!({ "url": "ldaps://x.example.com", "insecure_plain_ldap": true }),
            "only for an ldap:// address",
        ),
        (json!({ "url": "http://x.example.com" }), "ldaps:// or ldap://"),
        (json!({ "bind_password_file": null }), "go together"),
        (json!({ "user_filter": "(uid=ann)" }), "{username}"),
        (json!({ "user_filter": "(uid={username}" }), "user_filter"),
        (json!({ "group_filter": "(member=x)" }), "{dn}"),
        (json!({ "directory": "novell" }), "active-directory or ldap"),
        (json!({ "user_base": " " }), "user_base"),
        (json!({ "email_attribute": "mail;x" }), "attribute's name"),
    ] {
        let mut v = settings(dir.path(), json!({}));
        for (k, x) in extra.as_object().unwrap() {
            if x.is_null() {
                v.as_object_mut().unwrap().remove(k);
            } else {
                v[k] = x.clone();
            }
        }
        let why = Ldap::read(&v).unwrap_err();
        assert!(why.contains(says), "{extra}: {why}");
    }
}

#[test]
fn a_groups_name_is_its_first_value() {
    assert_eq!(
        first_value("cn=Engineering,ou=groups,dc=example,dc=com").as_deref(),
        Some("Engineering")
    );
    assert_eq!(
        first_value("CN=Sales\\, North,OU=Groups").as_deref(),
        Some("Sales, North")
    );
    assert_eq!(first_value("cn=a+uid=b,dc=x").as_deref(), Some("a"));
    assert_eq!(first_value("nothing"), None);
}
