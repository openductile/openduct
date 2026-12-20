// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `email_check` with no network: the form of an address, roles, the lists, the verdicts, and a domain's mail
//! records through a stand-in for DNS - which also counts the lookups, one a domain.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Mutex;

use serde_json::{Value as Json, json};

use super::*;
use crate::apps::Credential;
use crate::run::HttpRequest;

/// DNS as a table: a domain's answer, or none in time.
#[derive(Default)]
struct Dns {
    asked: Mutex<Vec<String>>,
}

impl Effects for Dns {
    fn http<'a>(&'a self, _: HttpRequest) -> crate::agent::Pending<'a> {
        Box::pin(async { Err("no requests".to_owned()) })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> crate::agent::Pending<'a> {
        Box::pin(async { Err("no topics".to_owned()) })
    }
    fn file<'a>(&'a self, _: &'a str) -> crate::agent::Pending<'a> {
        Box::pin(async { Err("no files".to_owned()) })
    }
    fn credential(&self, _: &str) -> Result<Credential, String> {
        Err("no credentials".to_owned())
    }
    fn mail_servers<'a>(&'a self, domain: &'a str) -> crate::agent::Pending<'a> {
        self.asked.lock().unwrap().push(domain.to_owned());
        let found = match domain {
            "shop.example" => {
                json!({ "mx": [{ "host": "mx2.shop.example.", "preference": 20 }, { "host": "MX1.shop.example.", "preference": 10 }], "address": false, "nxdomain": false })
            }
            "gmail.com" => {
                json!({ "mx": [{ "host": "gmail-smtp-in.l.google.com.", "preference": 5 }], "address": false, "nxdomain": false })
            }
            "nomail.example" => {
                json!({ "mx": [{ "host": ".", "preference": 0 }], "address": false, "nxdomain": false })
            }
            "host.example" | "xn--bcher-kva.example" => {
                json!({ "mx": [], "address": true, "nxdomain": false })
            }
            "empty.example" => json!({ "mx": [], "address": false, "nxdomain": false }),
            "slow.example" => {
                return Box::pin(async {
                    Err("DNS did not say for slow.example: no answer in time".to_owned())
                });
            }
            _ => json!({ "mx": [], "address": false, "nxdomain": true }),
        };
        Box::pin(async move { Ok(Value::from_json(&found)) })
    }
}

fn checked(addresses: Json, mail_servers: bool) -> (Json, Vec<String>) {
    let dns = Dns::default();
    let out = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(check(&dns, &Value::from_json(&addresses), mail_servers))
        .unwrap();
    let asked = dns.asked.lock().unwrap().clone();
    (serde_json::from_str(&out.to_json()).unwrap(), asked)
}

#[test]
fn the_form_of_an_address_is_read_practically() {
    for good in [
        "ada@example.com",
        "Ada.Lovelace+news@Example.COM",
        "o'brien_1@sub.example.co.uk",
        "a@b.io",
        "josé@example.com",
        "x!#$%&'*+/=?^_`{|}~-y@example.com",
    ] {
        assert!(form_of(good).is_ok(), "{good}: {:?}", form_of(good));
    }
    let form = form_of("  Ada.Lovelace+news@Example.COM ").unwrap();
    assert_eq!(
        (form.local.as_str(), form.written.as_str(), form.unusual),
        ("Ada.Lovelace+news", "example.com", false)
    );
    // An internationalized domain is kept as written and looked up in its ASCII form.
    let idn = form_of("info@Bücher.example").unwrap();
    assert_eq!(
        (idn.written.as_str(), idn.domain.as_str()),
        ("bücher.example", "xn--bcher-kva.example")
    );
    // A quoted local part is allowed, and rare.
    assert!(form_of("\"ada lovelace\"@example.com").unwrap().unusual);
    let long = format!("{}@example.com", "a".repeat(65));
    let wide = format!("a@{}.com", "b".repeat(64));
    let deep = format!("a@{}com", "b.".repeat(130));
    for (bad, says) in [
        ("ada.example.com", "no @"),
        ("@example.com", "nothing before"),
        ("ada@", "nothing after"),
        ("ada@@example.com", "more than one @"),
        ("ada lovelace@example.com", "a space"),
        ("ada@exa mple.com", "a space"),
        (".ada@example.com", "a dot at the start"),
        ("ada..l@example.com", "two dots together"),
        ("ada@example", "no dot"),
        ("ada@example..com", "two dots together"),
        ("ada@-example.com", "not a part of a domain"),
        ("ada@exam_ple.com", "not a part of a domain"),
        ("ada@[192.0.2.1]", "in brackets"),
        ("ada@192.0.2.1", "ends in a number"),
        ("ada(x)@example.com", "before the @"),
        (long.as_str(), "more than 64"),
        (wide.as_str(), "not a part of a domain"),
        (deep.as_str(), "more than 253"),
    ] {
        let e = form_of(bad).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
}

#[test]
fn roles_and_the_lists_are_told_from_people_and_companies() {
    for role in [
        "info",
        "Sales",
        "no-reply",
        "no_reply",
        "NoReply",
        "support+eu",
        "web.master",
        "customer-service",
    ] {
        assert!(is_role(role), "{role}");
    }
    for person in ["ada", "ada.info", "information", "salesforce", "infos"] {
        assert!(!is_role(person), "{person}");
    }
    assert!(is_disposable("mailinator.com"));
    assert!(
        is_disposable("inbox.mailinator.com"),
        "a name under a disposable provider's"
    );
    assert!(!is_disposable("example.com") && !is_disposable("gmail.com") && !is_disposable("com"));
    for free in [
        "gmail.com",
        "hotmail.de",
        "yahoo.co.uk",
        "gmx.at",
        "proton.me",
        "web.de",
        "live.com",
    ] {
        assert!(is_free(free), "{free}");
    }
    for own in [
        "example.com",
        "yahoo.example.co.uk",
        "livestock.com",
        "mail.example.com",
    ] {
        assert!(!is_free(own), "{own}");
    }
}

#[test]
fn addresses_are_sorted_into_good_risky_and_bad_with_reasons() {
    let (out, _) = checked(
        json!([
            "Ada@Shop.example",
            "info@shop.example",
            // A free mailbox, written in two parts: no address at a personal provider is spelled out in this
            // repository (three letters is also shorter than that provider lets a mailbox be).
            (["ada", "gmail.com"].join("@")),
            "x@mailinator.com",
            "ada@nomail.example",
            "ada@host.example",
            "ada@empty.example",
            "ada@nowhere.example",
            "ada@slow.example",
            "not an address",
            "\"a b\"@shop.example",
            "kontakt@bücher.example",
            null,
        ]),
        true,
    );
    let of = |i: usize| &out["results"][i];
    let verdict = |i: usize| (of(i)["verdict"].as_str().unwrap(), of(i)["reasons"].clone());
    assert_eq!(verdict(0), ("good", json!([])));
    assert_eq!(of(0)["normalized"], "Ada@shop.example");
    assert_eq!(
        of(0)["mail_servers"],
        json!(["mx1.shop.example", "mx2.shop.example"]),
        "by preference"
    );
    assert_eq!(of(0)["accepts_mail"], true);
    assert_eq!(verdict(1), ("risky", json!(["role"])));
    // A free mailbox is its own flag, not a risk: many real customers write from one.
    assert_eq!(verdict(2), ("good", json!([])));
    assert_eq!(of(2)["free_mailbox"], true);
    assert_eq!(verdict(3).1, json!(["no_such_domain", "disposable"]));
    assert_eq!(of(3)["disposable"], true);
    // A null MX: the domain says it takes no mail.
    assert_eq!(verdict(4), ("bad", json!(["no_mail_servers"])));
    assert_eq!(of(4)["accepts_mail"], false);
    // No MX and an address of its own: mail goes to the domain itself.
    assert_eq!(verdict(5), ("good", json!([])));
    assert_eq!(
        (&of(5)["accepts_mail"], &of(5)["mail_servers"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(verdict(6), ("bad", json!(["no_mail_servers"])));
    assert_eq!(verdict(7), ("bad", json!(["no_such_domain"])));
    // DNS did not say in time: not known, so risky - never bad.
    assert_eq!(verdict(8), ("risky", json!(["dns_unsure"])));
    assert_eq!(of(8)["accepts_mail"], Json::Null);
    assert_eq!(verdict(9), ("bad", json!(["form"])));
    assert_eq!(
        (&of(9)["form_ok"], &of(9)["domain"]),
        (&json!(false), &Json::Null)
    );
    assert_eq!(verdict(10), ("risky", json!(["unusual_form"])));
    assert_eq!(verdict(11), ("risky", json!(["role"])));
    assert_eq!(of(11)["domain"], "xn--bcher-kva.example");
    assert_eq!(
        out["results"].as_array().unwrap().len(),
        12,
        "a null among them is left out"
    );
    assert_eq!(
        (&out["good"], &out["risky"], &out["bad"]),
        (&json!(3), &json!(4), &json!(5))
    );
}

#[test]
fn each_domain_is_looked_up_once_and_not_at_all_when_not_asked() {
    let many: Vec<String> = (0..300)
        .map(|i| {
            format!(
                "user{i}@{}",
                ["shop.example", "gmail.com", "nowhere.example"][i % 3]
            )
        })
        .collect();
    let (out, mut asked) = checked(json!(many), true);
    asked.sort();
    assert_eq!(asked, ["gmail.com", "nowhere.example", "shop.example"]);
    assert_eq!(out["domains_looked_up"], 3);
    assert_eq!((&out["good"], &out["bad"]), (&json!(200), &json!(100)));
    // Without the lookup: form and lists only, and whether the domain takes mail is not known.
    let (out, asked) = checked(json!(["ada@nowhere.example", "info@shop.example"]), false);
    assert!(asked.is_empty());
    assert_eq!(out["results"][0]["verdict"], "good");
    assert_eq!(out["results"][0]["accepts_mail"], Json::Null);
    assert_eq!(out["results"][1]["verdict"], "risky");
    // One address in: its result is the step's own, too.
    let (one, _) = checked(json!("info@shop.example"), true);
    assert_eq!(
        (&one["verdict"], &one["role"], &one["results"][0]["verdict"]),
        (&json!("risky"), &json!(true), &json!("risky"))
    );
    let dns = Dns::default();
    let too_many = Value::from_json(&json!(vec!["a@b.example"; MAX_ADDRESSES + 1]));
    let e = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(check(&dns, &too_many, false))
        .unwrap_err();
    assert!(e.contains("at most 10000"), "{e}");
}

/// The system's own resolver, asked for real: only when OPENDUCT_TEST_DNS is set, since it needs the network.
#[test]
fn a_real_lookup_reads_mail_servers_and_a_name_that_is_not_there() {
    if std::env::var("OPENDUCT_TEST_DNS").is_err() {
        eprintln!("skipped: OPENDUCT_TEST_DNS is not set");
        return;
    }
    let ask = |domain: &'static str| {
        let found = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(look_up(domain))
            .unwrap();
        serde_json::from_str::<Json>(&found.to_json()).unwrap()
    };
    let gmail = ask("gmail.com");
    assert!(!gmail["mx"].as_array().unwrap().is_empty(), "{gmail}");
    // .invalid is never registered (RFC 2606).
    assert_eq!(ask("no-such-name-openduct.invalid")["nxdomain"], true);
    // example.com publishes a null MX (RFC 7505).
    let null = ask("example.com");
    assert_eq!(accepts(Some(&Ok(null.clone()))).0, Some(false), "{null}");
}

#[test]
fn a_workflow_checks_a_list_and_a_test_run_looks_nothing_up() {
    let workflow = crate::Workflow::parse(
        "name: Leads\nsteps:\n  - name: checked\n    email_check: { addresses: '{{ value.list }}' }\n",
    )
    .unwrap();
    let event = crate::Event {
        value: Value::from_json(&json!({ "list": ["ada@shop.example", "ada@nowhere.example"] })),
        details: Value::Null,
    };
    let go = |effects: &dyn Effects| {
        let record = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(crate::run(&workflow, &event, effects));
        serde_json::from_str::<Json>(&record.steps[0].result.to_json()).unwrap()
    };
    let real = go(&Dns::default());
    assert_eq!((&real["good"], &real["bad"]), (&json!(1), &json!(1)), "{real}");
    // A test run asks DNS nothing: whether a domain takes mail is not known there.
    let tried = go(&crate::DryRun::default());
    assert_eq!(tried["risky"], 2, "{tried}");
    assert_eq!(tried["results"][0]["reasons"], json!(["dns_unsure"]));
    for (settings, says) in [
        (
            "{ mail_servers: true }",
            "email_check.addresses: an address, or a list of them",
        ),
        (
            "{ addresses: a@b.example, mail_servers: maybe }",
            "mail_servers: true or false",
        ),
        (
            "{ addresses: a@b.example, probe: true }",
            "probe: not one of its settings",
        ),
    ] {
        let e = crate::Workflow::parse(&format!(
            "name: x\nsteps:\n  - name: c\n    email_check: {settings}\n"
        ))
        .unwrap_err();
        assert!(e.contains(says), "{settings}: {e}");
    }
}
