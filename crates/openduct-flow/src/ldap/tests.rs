// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use openduct_expr::{Env, Value};
use serde_json::{Value as Json, json};

use super::*;
use crate::template::{Format, Template};

fn template(source: &Json, at: &str) -> Result<Template, String> {
    match source {
        Json::String(s) => {
            Template::read(s, openduct_expr::DEFAULT, Format::Formulas).map_err(|e| format!("{at}: {e}"))
        }
        other => Ok(Template::text(&other.to_string())),
    }
}

fn read(body: Json) -> Result<LdapStep, String> {
    parse(&body, "steps[0].ldap", &template)
}

fn made(body: Json, value: Json) -> Result<(Ber, Json), String> {
    let step = read(body)?;
    let value = Value::from_json(&value);
    request(&step, &Env::of(&value))
}

#[test]
fn each_action_takes_its_own_settings() {
    let s = read(json!({ "credential": "d", "action": "search", "base": "dc=example,dc=com" })).unwrap();
    assert_eq!((s.scope, s.limit), (Scope::Sub, LIMIT));
    let why = read(json!({ "credential": "d", "action": "search", "base": "dc=example,dc=com", "dn": "x" }))
        .unwrap_err();
    assert!(
        why.contains("steps[0].ldap.dn: not a setting of ldap's search"),
        "{why}"
    );
    for (body, says) in [
        (
            json!({ "credential": "d", "action": "modify", "dn": "x" }),
            "search, add, change, delete",
        ),
        (json!({ "action": "delete", "dn": "x" }), "credential"),
        (
            json!({ "credential": "d", "action": "search" }),
            "base: where to search",
        ),
        (
            json!({ "credential": "d", "action": "search", "base": "dc=x", "scope": "all" }),
            "sub (all under base)",
        ),
        (
            json!({ "credential": "d", "action": "search", "base": "dc=x", "limit": 0 }),
            "1 to 10000",
        ),
        (
            json!({ "credential": "d", "action": "search", "base": "dc=x", "attributes": ["c n"] }),
            "not an attribute's name",
        ),
        (
            json!({ "credential": "d", "action": "search", "base": "dc=x", "filter": "(cn=a" }),
            "filter",
        ),
        (
            json!({ "credential": "d", "action": "delete" }),
            "dn: the entry's name",
        ),
        (
            json!({ "credential": "d", "action": "add", "dn": "cn=a,dc=x" }),
            "the new entry's attributes",
        ),
        (
            json!({ "credential": "d", "action": "add", "dn": "cn=a,dc=x", "attributes": { "cn": { "a": 1 } } }),
            "a value, or a list",
        ),
        (
            json!({ "credential": "d", "action": "add", "dn": "cn=a,dc=x", "attributes": { "cn": null } }),
            "a value, or a list",
        ),
        (
            json!({ "credential": "d", "action": "change", "dn": "cn=a,dc=x" }),
            "what to change",
        ),
        (
            json!({ "credential": "d", "action": "change", "dn": "cn=a,dc=x", "replace": { "bad name": "x" } }),
            "not an attribute's name",
        ),
    ] {
        let why = read(body.clone()).unwrap_err();
        assert!(why.contains(says), "{body}: {why}");
    }
    for ok in ["cn", "userPassword;binary", "2.5.4.3", "msDS-UserAccountDisabled"] {
        assert!(attribute_ok(ok), "{ok}");
    }
    for bad in ["", "1cn", "c n", "cn;", "a..b", "cn=x"] {
        assert!(!attribute_ok(bad), "{bad}");
    }
}

#[test]
fn a_search_is_sent_as_rfc_4511_writes_it() {
    let (op, shown) = made(
        json!({ "credential": "d", "action": "search", "base": "ou=people,dc=example,dc=com", "scope": "one", "filter": "(mail={{ value.email }})", "attributes": ["cn", "mail"], "limit": 5 }),
        json!({ "email": "ann@example.com" }),
    )
    .unwrap();
    assert_eq!(op.tag(), 0x63);
    let i = op.items();
    assert_eq!(i[0].text(), "ou=people,dc=example,dc=com");
    assert_eq!(
        (i[1].number(), i[2].number(), i[3].number(), i[4].number()),
        (Some(1), Some(0), Some(5), Some(SEARCH_TIME))
    );
    assert_eq!(
        i[6],
        Ber::Constructed(0xa3, vec![Ber::octets("mail"), Ber::octets("ann@example.com")])
    );
    assert_eq!(i[7].items().len(), 2);
    assert_eq!(shown["filter"], "(mail=ann@example.com)");
    let (all, _) = made(
        json!({ "credential": "d", "action": "search", "base": "dc=x" }),
        json!({}),
    )
    .unwrap();
    assert_eq!(
        all.items()[6],
        Ber::Primitive(0x87, b"objectClass".to_vec()),
        "every entry unless it says"
    );
}

#[test]
fn a_value_never_widens_a_search_or_moves_an_entry() {
    let (op, shown) = made(
        json!({ "credential": "d", "action": "search", "base": "dc=example,dc=com", "filter": "(&(objectClass=person)(uid={{ value.uid }}))" }),
        json!({ "uid": "*)(|(uid=*" }),
    )
    .unwrap();
    assert_eq!(
        shown["filter"],
        "(&(objectClass=person)(uid=\\2a\\29\\28|\\28uid=\\2a))"
    );
    assert_eq!(
        op.items()[6].items()[1],
        Ber::Constructed(0xa3, vec![Ber::octets("uid"), Ber::octets("*)(|(uid=*")])
    );
    let (_, shown) = made(
        json!({ "credential": "d", "action": "delete", "dn": "uid={{ value.uid }},ou=people,dc=example,dc=com" }),
        json!({ "uid": "x,ou=admins" }),
    )
    .unwrap();
    assert_eq!(shown["dn"], "uid=x\\,ou\\=admins,ou=people,dc=example,dc=com");
}

#[test]
fn adds_and_changes_carry_their_values() {
    let (op, shown) = made(
        json!({ "credential": "d", "action": "add", "dn": "uid={{ value.uid }},ou=people,dc=example,dc=com",
                "attributes": { "objectClass": ["top", "inetOrgPerson"], "cn": "{{ value.name }}", "sn": "Lee", "mail": "{{ value.mails }}", "employeeNumber": 7, "title": "{{ value.none }}" } }),
        json!({ "uid": "ann", "name": "Ann Lee", "mails": ["ann@example.com", "a.lee@example.com"] }),
    )
    .unwrap();
    assert_eq!(op.tag(), 0x68);
    assert_eq!(
        shown["attributes"],
        json!({ "objectClass": ["top", "inetOrgPerson"], "cn": ["Ann Lee"], "sn": ["Lee"], "mail": ["ann@example.com", "a.lee@example.com"], "employeeNumber": ["7"] }),
        "a value worked out to nothing is left out"
    );
    let (op, shown) = made(
        json!({ "credential": "d", "action": "change", "dn": "uid=ann,dc=x", "replace": { "title": "{{ value.title }}" }, "add": { "memberOf": "cn=staff,dc=x" }, "remove": { "telephoneNumber": [] } }),
        json!({ "title": "Head of sales" }),
    )
    .unwrap();
    let ops: Vec<i64> = op.items()[1]
        .items()
        .iter()
        .map(|c| c.items()[0].number().unwrap())
        .collect();
    assert_eq!(ops, [0, 1, 2]);
    assert_eq!(
        shown["changes"][2],
        json!({ "replace": "title", "values": ["Head of sales"] })
    );
    assert_eq!(
        shown["changes"][1],
        json!({ "remove": "telephoneNumber", "values": [] })
    );
    let why = made(
        json!({ "credential": "d", "action": "change", "dn": "uid=ann,dc=x", "replace": { "title": "{{ value.t }}" } }),
        json!({ "t": { "a": 1 } }),
    )
    .unwrap_err();
    assert!(why.contains("not a list or a record"), "{why}");
    let why = made(
        json!({ "credential": "d", "action": "change", "dn": "uid=ann,dc=x", "replace": { "title": "{{ value.missing }}" } }),
        json!({}),
    )
    .unwrap_err();
    assert!(
        why.contains("title: worked out to nothing - to remove its values, write remove: {title: []}"),
        "{why}"
    );
    let many: Vec<String> = (0..=MAX_VALUES).map(|i| i.to_string()).collect();
    let why = made(json!({ "credential": "d", "action": "add", "dn": "cn=a,dc=x", "attributes": { "cn": "{{ value.m }}" } }), json!({ "m": many })).unwrap_err();
    assert!(why.contains("at most 1000 values"), "{why}");
    let why = made(
        json!({ "credential": "d", "action": "delete", "dn": "{{ value.dn }}" }),
        json!({ "dn": "" }),
    )
    .unwrap_err();
    assert!(why.contains("the entry's name"), "{why}");
}

#[tokio::test]
async fn a_test_run_sends_nothing_and_shows_the_request() {
    let step = read(json!({ "credential": "d", "action": "change", "dn": "uid={{ value.uid }},dc=x", "replace": { "title": "Lead" } })).unwrap();
    let value = Value::from_json(&json!({ "uid": "ann" }));
    let shown = run(&crate::DryRun::default(), &step, &Env::of(&value))
        .await
        .unwrap();
    let shown: Json = serde_json::from_str(&shown.to_json()).unwrap();
    assert_eq!(shown["test"], "not sent");
    assert_eq!(shown["ldap"], "change");
    assert_eq!(shown["dn"], "uid=ann,dc=x");
}

#[test]
fn values_that_are_not_text_are_given_as_base64() {
    assert_eq!(shown_value(b"Ann"), json!("Ann"));
    assert_eq!(shown_value(&[0xff, 0x00, 0x10]), json!("/wAQ"));
}
