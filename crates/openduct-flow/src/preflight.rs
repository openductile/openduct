// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What to look at before a workflow goes live: the things that work in a test and hurt afterwards. Nothing here
//! refuses a workflow - a workflow that reads well is run as it is - these are a person's reminders, each naming
//! where it is and what to do:
//!
//! - nothing is set for when a step that reaches outside fails;
//! - a webhook anyone who knows its address can start;
//! - a key or a token written into a step, where a credential belongs;
//! - a workflow too long to follow, or steps in a row that only shape data;
//! - an HTTP step that takes any certificate.
//!
//! A warning never repeats a value it found: a key is named by its step and its kind, not shown.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value as Json;

use crate::model::{Kind, Step, Trigger, Workflow};

/// More steps than this in one workflow are hard to follow and to mend.
pub const LONG: usize = 30;
/// This many steps in a row that only shape data are worth one step.
pub const SHAPING_RUN: usize = 4;
/// The most steps one warning names.
const NAMED: usize = 5;
/// The most warnings of one kind (a file full of keys says so six times, not six hundred).
const MOST_OF_A_KIND: usize = 6;

/// One thing to look at.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Warning {
    /// What kind it is: `no-failure-plan`, `open-webhook`, `key-in-step`, `long-workflow`, `shaping-run`,
    /// `unchecked-certificate`, `send-guard`.
    pub code: &'static str,
    /// The step it is about, when it is about one.
    pub step: Option<String>,
    /// What it is and what to do, in a sentence or two.
    pub text: String,
}

/// What to look at in `workflow` before it goes live; `definition` is the file it was read from (its `steps` are
/// read for keys written into them).
pub fn warnings(workflow: &Workflow, definition: &Json) -> Vec<Warning> {
    let mut out = Vec::new();
    open_webhook(workflow, &mut out);
    no_failure_plan(workflow, &mut out);
    keys_in_steps(definition, &mut out);
    long(workflow, &mut out);
    shaping_runs(&workflow.steps, &mut out);
    unchecked_certificates(workflow, &mut out);
    out.extend(crate::send_guard::raw::warnings(workflow)); // HTTP steps the send guard holds
    // Those the workflow says were looked at and set aside (`looked_at`: a kind, or a kind and its step as
    // `kind:step`) are not said again.
    let set_aside: Vec<&str> = definition
        .get("looked_at")
        .and_then(Json::as_array)
        .map(|all| all.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    out.retain(|w| {
        let own = w.step.as_ref().map(|step| format!("{}:{step}", w.code));
        !set_aside
            .iter()
            .any(|a| *a == w.code || own.as_deref() == Some(*a))
    });
    out
}

/// HTTP steps that take any certificate: said each time, as they are left so on purpose.
fn unchecked_certificates(workflow: &Workflow, out: &mut Vec<Warning>) {
    let mut said = 0;
    each(&workflow.steps, &mut |step| {
        if let Kind::Http(http) = &step.kind
            && http.certificate_unchecked
            && said < MOST_OF_A_KIND
        {
            said += 1;
            out.push(Warning {
                code: "unchecked-certificate",
                step: Some(step.name.clone()),
                text: format!(
                    "{} takes any certificate (certificate: unchecked): whoever sits between this server and it could \
                     read and change what it sends and gets. Keep it for a device or a test server of your own, and \
                     send no secret it does not need.",
                    step.name
                ),
            });
        }
    });
}

fn open_webhook(workflow: &Workflow, out: &mut Vec<Warning>) {
    for named in &workflow.triggers {
        // A token written as "" asks for none.
        let open = match &named.trigger {
            Trigger::Webhook {
                token,
                credential,
                allow_from,
                ..
            } => {
                token.as_deref().is_none_or(|t| t.trim().is_empty())
                    && credential.is_none()
                    && allow_from.is_empty()
            }
            _ => false,
        };
        if !open {
            continue;
        }
        let address = match &named.name {
            Some(name) => format!("of its webhook {name}"),
            None => format!("/hooks/{}", workflow.id),
        };
        out.push(Warning {
            code: "open-webhook",
            step: None,
            text: format!(
                "Anyone who knows the address {address} can start this workflow: give its trigger a `token`, \
                 which callers must send, a `credential` they sign in with, or the addresses they call from \
                 (`allow_from`), and check what arrives before acting on it."
            ),
        });
    }
}

/// Whether a step reaches something outside the workflow that can fail for a moment: a service, a model, a server.
fn reaches_outside(kind: &Kind) -> bool {
    if let Kind::Extra(e) = kind {
        return e.reaches_outside();
    }
    matches!(
        kind,
        Kind::Http(_)
            | Kind::App(_)
            | Kind::Defined(_)
            | Kind::Sql { .. }
            | Kind::Email(_)
            | Kind::Ai(_)
            | Kind::Agent(_)
            | Kind::Mcp(_)
            | Kind::Retrieval(_)
            | Kind::Database(_)
            | Kind::Mongo(_)
            | Kind::Ldap(_)
            | Kind::Storage(_)
            | Kind::Web(_)
            | Kind::Mailbox(_)
            | Kind::RunWorkflow { .. }
    )
}

/// Every step, with those inside a branch, a loop or a switch.
pub(crate) fn each<'a>(steps: &'a [Step], f: &mut dyn FnMut(&'a Step)) {
    for step in steps {
        f(step);
        each(&step.undo, f); // what undoes it
        match &step.kind {
            Kind::If { then, otherwise, .. } => {
                each(then, f);
                each(otherwise, f);
            }
            Kind::ForEach { steps, .. } => each(steps, f),
            Kind::Parallel(_) | Kind::Repeat(_) => {
                for held in step.kind.held() {
                    each(held, f);
                }
            }
            Kind::Switch { cases, otherwise } => {
                for case in cases {
                    each(&case.steps, f);
                }
                each(otherwise, f);
            }
            _ => {}
        }
    }
}

fn no_failure_plan(workflow: &Workflow, out: &mut Vec<Warning>) {
    let mut outside = Vec::new();
    let mut planned = false;
    each(&workflow.steps, &mut |step| {
        if reaches_outside(&step.kind) {
            outside.push(step.name.as_str());
            planned |= step.attempts > 1 || step.continue_on_error;
        }
    });
    if outside.is_empty() || planned {
        return;
    }
    let more = outside.len().saturating_sub(NAMED);
    let mut names = outside.iter().take(NAMED).copied().collect::<Vec<_>>().join(", ");
    if more > 0 {
        names.push_str(&format!(" and {more} more"));
    }
    out.push(Warning {
        code: "no-failure-plan",
        step: None,
        text: format!(
            "Nothing is set for when a step fails: {} reach{} outside ({names}) and none tries again or carries \
             on. A run that fails is kept on the workflow's failed list and nobody is told. Give the steps that \
             can fail for a moment `retry: {{attempts: 3}}`, and add a workflow whose trigger is \
             `failed: {{workflow: {}}}` to act on the rest.",
            if outside.len() == 1 {
                "1 step".to_owned()
            } else {
                format!("{} steps", outside.len())
            },
            if outside.len() == 1 { "es" } else { "" },
            workflow.id
        ),
    });
}

/// The shapes of keys people paste: (what it is, how it looks). Kept to shapes that are a key and nothing else.
static KEYS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        (
            "an OpenAI or Anthropic key",
            r"\bsk-(?:ant-|proj-)?[A-Za-z0-9_-]{20,}",
        ),
        ("a Slack token", r"\bxox[abprs]-[A-Za-z0-9-]{10,}"),
        (
            "a GitHub token",
            r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,})",
        ),
        ("an AWS access key", r"\bA(?:KIA|SIA)[0-9A-Z]{16}\b"),
        ("a Google API key", r"\bAIza[0-9A-Za-z_-]{35}\b"),
        ("a Stripe key", r"\b[sr]k_(?:live|test)_[A-Za-z0-9]{16,}"),
        (
            "a signed token (JWT)",
            r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        ),
        ("a bearer token", r"(?i)\bbearer\s+[A-Za-z0-9._~+/-]{20,}=*"),
        ("a private key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
        (
            "a key in an address",
            r"(?i)[?&](?:api[_-]?key|access[_-]?token|token|key|secret|password)=[A-Za-z0-9._~-]{12,}",
        ),
    ]
    .into_iter()
    .filter_map(|(what, pattern)| Regex::new(pattern).ok().map(|r| (what, r)))
    .collect()
});

/// Header and field names whose value is a secret when it is written out.
const SECRET_NAMES: &[&str] = &[
    "authorization",
    "x-api-key",
    "api-key",
    "apikey",
    "api_key",
    "x-auth-token",
    "access_token",
    "client_secret",
    "password",
];

/// Whether `text` is written out: not an expression, not a credential's field, not a stand-in.
fn written_out(text: &str) -> bool {
    !crate::template::is_worked_out(text)
        && !text.contains("credential")
        && !text.contains("example")
        && !text.contains("•")
}

fn keys_in_steps(definition: &Json, out: &mut Vec<Warning>) {
    let Some(steps) = definition.get("steps").and_then(Json::as_array) else {
        return;
    };
    let mut found = 0;
    for step in steps {
        let name = step
            .get("name")
            .and_then(Json::as_str)
            .unwrap_or("a step")
            .to_owned();
        let mut kinds: Vec<&'static str> = Vec::new();
        scan(step, None, &mut kinds);
        kinds.dedup();
        for what in kinds {
            if found == MOST_OF_A_KIND {
                return;
            }
            found += 1;
            out.push(Warning {
                code: "key-in-step",
                step: Some(name.clone()),
                text: format!(
                    "The step {name} has what looks like {what} written into it. Anyone who can read the \
                     workflow can read it, and it is copied wherever the file goes: keep it in a credential and \
                     name the credential in the step. If it was ever shared, replace the key at its vendor."
                ),
            });
        }
    }
}

/// Finds key shapes in every text under `value`; `field` is the name the text stands under.
fn scan(value: &Json, field: Option<&str>, kinds: &mut Vec<&'static str>) {
    match value {
        Json::String(text) if written_out(text) => {
            if let Some((what, _)) = KEYS.iter().find(|(_, shape)| shape.is_match(text)) {
                if !kinds.contains(what) {
                    kinds.push(what);
                }
            } else if field.is_some_and(|f| SECRET_NAMES.contains(&f.to_ascii_lowercase().as_str()))
                && text.trim().len() >= 12
                && !text.contains(' ')
                && !kinds.contains(&"a secret")
            {
                kinds.push("a secret");
            }
        }
        Json::Array(items) => items.iter().for_each(|v| scan(v, field, kinds)),
        Json::Object(fields) => {
            for (k, v) in fields {
                // A browse tool's and a command's `secrets` name credentials' fields (`password: portal.password`,
                // `API_TOKEN: billing-api.token`), which is how a secret is kept out of a step: what each is called
                // says nothing. A key's own shape is still found.
                if matches!(field, Some("browse" | "command")) && k == "secrets" {
                    v.as_object()
                        .into_iter()
                        .flat_map(|named| named.values())
                        .for_each(|named| scan(named, None, kinds));
                // A credential is named, not written: `credential: my-account` is how it should be.
                } else if k != "credential" && k != "name" {
                    scan(v, Some(k), kinds);
                }
            }
        }
        _ => {}
    }
}

/// How many steps a workflow has: those of its branches, cases and loops too - every step a run may take. What
/// `openduct workflow check` says it has, and what [`LONG`] is counted against.
#[must_use]
pub fn step_count(workflow: &Workflow) -> usize {
    let mut count = 0;
    each(&workflow.steps, &mut |_| count += 1);
    count
}

fn long(workflow: &Workflow, out: &mut Vec<Warning>) {
    let count = step_count(workflow);
    if count > LONG {
        out.push(Warning {
            code: "long-workflow",
            step: None,
            text: format!(
                "This workflow has {count} steps. One this long is hard to follow, to test and to mend: move a \
                 part that does one thing into a workflow of its own and call it with a `run_workflow` step."
            ),
        });
    }
}

/// Whether a step only shapes the data it has: no reaching outside, no deciding.
fn shapes(kind: &Kind) -> bool {
    matches!(kind, Kind::Set(_) | Kind::DateTime(_))
}

fn shaping_runs(steps: &[Step], out: &mut Vec<Warning>) {
    fn close(run: &mut Vec<&str>, out: &mut Vec<Warning>) {
        let said = out.iter().filter(|w| w.code == "shaping-run").count();
        if run.len() >= SHAPING_RUN && said < MOST_OF_A_KIND {
            out.push(Warning {
                code: "shaping-run",
                step: run.first().map(|s| (*s).to_owned()),
                text: format!(
                    "{} steps in a row only shape data ({} to {}). One `set` step with an expression for each \
                     field does the same and is easier to read.",
                    run.len(),
                    run.first().copied().unwrap_or_default(),
                    run.last().copied().unwrap_or_default()
                ),
            });
        }
        run.clear();
    }
    let mut run: Vec<&str> = Vec::new();
    for step in steps {
        if shapes(&step.kind) {
            run.push(&step.name);
            continue;
        }
        close(&mut run, out);
        match &step.kind {
            Kind::If { then, otherwise, .. } => {
                shaping_runs(then, out);
                shaping_runs(otherwise, out);
            }
            Kind::ForEach { steps, .. } => shaping_runs(steps, out),
            Kind::Parallel(_) | Kind::Repeat(_) => {
                for held in step.kind.held() {
                    shaping_runs(held, out);
                }
            }
            Kind::Switch { cases, otherwise } => {
                for case in cases {
                    shaping_runs(&case.steps, out);
                }
                shaping_runs(otherwise, out);
            }
            _ => {}
        }
    }
    close(&mut run, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(yaml: &str) -> Vec<Warning> {
        let definition = crate::yaml_to_json(yaml).unwrap();
        let workflow = Workflow::from_json(&definition, Some("orders")).unwrap();
        warnings(&workflow, &definition)
    }

    fn codes(yaml: &str) -> Vec<&'static str> {
        look(yaml).into_iter().map(|w| w.code).collect()
    }

    const QUIET: &str = "
name: Orders
trigger: { webhook: { token: a-long-token-of-its-own } }
steps:
  - name: fetch
    http: { url: \"https://api.example.com/orders/{{ value.id }}\", credential: shop }
    retry: { attempts: 3 }
  - name: shaped
    set: { total: steps.fetch.body.total }
";

    #[test]
    fn a_workflow_that_plans_for_failure_and_checks_its_caller_has_nothing_to_look_at() {
        assert_eq!(look(QUIET), Vec::new());
    }

    #[test]
    fn an_http_step_that_takes_any_certificate_is_said() {
        let unchecked = QUIET.replace("credential: shop }", "credential: shop, certificate: unchecked }");
        let said = look(&unchecked);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(
            (said[0].code, said[0].step.as_deref()),
            ("unchecked-certificate", Some("fetch"))
        );
        assert!(said[0].text.contains("could read and change"), "{}", said[0].text);
    }

    #[test]
    fn a_webhook_without_a_token_is_said_and_one_with_a_token_is_not() {
        let open = QUIET.replace("{ webhook: { token: a-long-token-of-its-own } }", "webhook");
        let said = look(&open);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].code, "open-webhook");
        assert!(said[0].text.contains("/hooks/orders"), "{}", said[0].text);
        // Another trigger has no address to guess.
        assert_eq!(
            codes(&QUIET.replace("{ webhook: { token: a-long-token-of-its-own } }", "manual")),
            Vec::<&str>::new()
        );
        // Callers who sign in with a credential: not open either.
        assert_eq!(
            codes(&QUIET.replace(
                "{ webhook: { token: a-long-token-of-its-own } }",
                "{ webhook: { credential: shop-hook } }"
            )),
            Vec::<&str>::new()
        );
        let both = QUIET.replace(
            "{ webhook: { token: a-long-token-of-its-own } }",
            "{ webhook: { token: t, credential: shop-hook } }",
        );
        assert!(
            Workflow::parse(&both)
                .unwrap_err()
                .contains("a token or a credential")
        );
        // Callers from listed addresses only: not open either; a list with what is not an address is refused.
        let listed = |list: &str| {
            QUIET.replace(
                "{ webhook: { token: a-long-token-of-its-own } }",
                &format!("{{ webhook: {{ allow_from: {list} }} }}"),
            )
        };
        assert_eq!(
            codes(&listed("[203.0.113.7, \"2001:db8::/32\"]")),
            Vec::<&str>::new()
        );
        assert_eq!(codes(&listed("[]")), ["open-webhook"]);
        let e = Workflow::parse(&listed("[203.0.113.7/33]")).unwrap_err();
        assert!(e.contains("webhook.allow_from: \"203.0.113.7/33\""), "{e}");
    }

    #[test]
    fn steps_that_reach_outside_with_no_retry_and_no_carrying_on_are_said_once() {
        let bare = QUIET.replace("    retry: { attempts: 3 }\n", "");
        let said = look(&bare);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].code, "no-failure-plan");
        assert!(
            said[0].text.contains("1 step reaches outside (fetch)"),
            "{}",
            said[0].text
        );
        assert!(
            said[0].text.contains("failed: {workflow: orders}"),
            "{}",
            said[0].text
        );
        // Carrying on is a plan too.
        assert_eq!(
            codes(&QUIET.replace("retry: { attempts: 3 }", "on_error: continue")),
            Vec::<&str>::new()
        );
        // A workflow that reaches nothing outside has nothing to fail for a moment.
        assert_eq!(
            codes(
                "
name: Sum
trigger: manual
steps:
  - name: total
    set: { total: value.a + value.b }
"
            ),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_step_inside_a_branch_counts_and_one_retry_anywhere_is_a_plan() {
        let nested = "
name: Orders
trigger: manual
steps:
  - name: big
    if:
      when: value.total > 100
      then:
        - name: tell
          http: { url: \"https://api.example.com/tell\", method: POST }
";
        assert_eq!(codes(nested), vec!["no-failure-plan"]);
        assert_eq!(
            codes(&nested.replace(
                "method: POST }",
                "method: POST }\n          retry: { attempts: 2 }"
            )),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_key_written_into_a_step_is_named_by_step_and_kind_and_never_shown() {
        // Made-up keys of the right shapes; none is a real one.
        let key = format!("sk-{}", "a1B2c3D4e5".repeat(4));
        let with = QUIET.replace(
            "credential: shop }",
            &format!("headers: {{ authorization: \"Bearer {key}\" }} }}"),
        );
        let said = look(&with);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].code, "key-in-step");
        assert_eq!(said[0].step.as_deref(), Some("fetch"));
        assert!(
            said[0].text.contains("an OpenAI or Anthropic key"),
            "{}",
            said[0].text
        );
        assert!(
            !said[0].text.contains(&key) && !said[0].text.contains("a1B2"),
            "{}",
            said[0].text
        );
    }

    #[test]
    fn a_browse_tool_s_secrets_name_credentials_fields_and_are_not_keys_written_in() {
        const RESEARCH: &str = "
name: Research
trigger: { webhook: { token: a-long-token-of-its-own } }
steps:
  - name: research
    agent:
      credential: model
      input: \"{{ value.q }}\"
      tools:
        - name: portal
          description: The supplier portal, in a browser.
          browse:
            start: https://portal.shop.test
            hosts: [portal.shop.test]
            secrets: { password: portal.password, api_key: supplier-portal.key }
    retry: { attempts: 2 }
";
        // `password: portal.password` names the credential portal's field: it is how a secret is kept out of a step.
        assert_eq!(look(RESEARCH), Vec::new());
        // A key of a known shape written there is still a key written in.
        let key = format!("sk-{}", "a1B2c3D4e5".repeat(4));
        let written = RESEARCH.replace("portal.password", &format!("portal.{key}"));
        let said = look(&written);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(
            (said[0].code, said[0].step.as_deref()),
            ("key-in-step", Some("research"))
        );
        // And a password written under that name anywhere else in the step is found as before.
        let elsewhere = RESEARCH.replace(
            "          browse:",
            "          note: { password: Zx9Qw8Er7Ty6Ui5Op4As3 }\n          browse:",
        );
        let definition = crate::yaml_to_json(&elsewhere).unwrap();
        let mut kinds = Vec::new();
        scan(&definition["steps"][0], None, &mut kinds);
        assert_eq!(kinds, ["a secret"]);
    }

    #[test]
    fn a_command_s_secrets_name_credentials_fields_and_are_not_keys_written_in() {
        const BACKUP: &str = "
name: Backup
trigger: { webhook: { token: a-long-token-of-its-own } }
steps:
  - name: dump
    command:
      program: pg_dump
      secrets: { PASSWORD: warehouse-db.password, API_KEY: storage-bucket.api_key }
  - name: helper
    agent:
      credential: model
      input: \"{{ value.q }}\"
      tools:
        - name: restart
          description: Restarts the service.
          command:
            program: svc
            secrets: { password: service-admin.password }
    retry: { attempts: 2 }
";
        // Each names a credential's field - what the variable is called says nothing - as a browse tool's do.
        assert_eq!(look(BACKUP), Vec::new());
        // A key of a known shape written there is still a key written in, in a step and in a tool.
        let key = format!("sk-{}", "a1B2c3D4e5".repeat(4));
        for (field, step) in [
            ("warehouse-db.password", "dump"),
            ("service-admin.password", "helper"),
        ] {
            let written = BACKUP.replace(field, &format!("warehouse-db.{key}"));
            let said = look(&written);
            assert_eq!(said.len(), 1, "{said:?}");
            assert_eq!(
                (said[0].code, said[0].step.as_deref()),
                ("key-in-step", Some(step))
            );
        }
        // A password written into the program's `env` is found as before.
        let in_env = BACKUP.replace(
            "      secrets: { PASSWORD",
            "      env: { PASSWORD: Zx9Qw8Er7Ty6Ui5Op4As3 }\n      secrets: { DB_PASSWORD",
        );
        let said = look(&in_env);
        assert!(
            said.iter()
                .any(|w| w.code == "key-in-step" && w.text.contains("a secret")),
            "{said:?}"
        );
    }

    #[test]
    fn keys_in_an_address_and_under_a_secret_name_are_found_and_expressions_are_not() {
        let in_address = QUIET.replace(
            "https://api.example.com/orders/{{ value.id }}\", credential: shop",
            "https://api.shop.test/orders?api_key=Zx9Qw8Er7Ty6Ui5Op4\"",
        );
        let said = look(&in_address);
        assert!(
            said.iter()
                .any(|w| w.code == "key-in-step" && w.text.contains("a key in an address")),
            "{said:?}"
        );
        let named = QUIET.replace(
            "credential: shop }",
            "headers: { x-api-key: \"Zx9Qw8Er7Ty6Ui5Op4As3\" } }",
        );
        assert!(look(&named).iter().any(|w| w.text.contains("a secret")));
        // The same header filled from a credential is how it should be.
        let from_credential = QUIET.replace(
            "credential: shop }",
            "headers: { x-api-key: \"{{ credential.key }}\" } }",
        );
        assert_eq!(codes(&from_credential), Vec::<&str>::new());
    }

    #[test]
    fn a_long_workflow_and_a_run_of_shaping_steps_are_said() {
        let mut long = String::from("name: Long\ntrigger: manual\nsteps:\n");
        for i in 0..=LONG {
            long.push_str(&format!("  - name: s{i}\n    where: value.n > {i}\n"));
        }
        assert_eq!(codes(&long), vec!["long-workflow"]);

        let mut shaping = String::from("name: Shape\ntrigger: manual\nsteps:\n");
        for i in 0..SHAPING_RUN {
            shaping.push_str(&format!("  - name: f{i}\n    set: {{ a{i}: value.n + {i} }}\n"));
        }
        let said = look(&shaping);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].code, "shaping-run");
        assert!(said[0].text.contains("f0 to f3"), "{}", said[0].text);
        // One fewer in a row is how people write.
        let fewer: String = shaping
            .lines()
            .take(3 + (SHAPING_RUN - 1) * 2)
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(codes(&fewer), Vec::<&str>::new());
    }

    #[test]
    fn a_reminder_looked_at_and_set_aside_is_not_said_again() {
        let steps: Vec<Json> = (0..LONG + 1)
            .map(|n| serde_json::json!({ "name": format!("s{n}"), "set": { "x": "{{ 1 }}" } }))
            .collect();
        let mut definition = serde_json::json!({ "name": "Long", "trigger": "manual", "steps": steps });
        let said = |d: &Json| {
            let w = Workflow::from_json(d, None).unwrap();
            warnings(&w, d).into_iter().map(|w| w.code).collect::<Vec<_>>()
        };
        assert!(said(&definition).contains(&"long-workflow"));
        definition["looked_at"] = serde_json::json!(["long-workflow"]);
        assert!(!said(&definition).contains(&"long-workflow"));
        // Set aside for another step only, or for another kind: still said.
        definition["looked_at"] = serde_json::json!(["long-workflow:s3", "open-webhook"]);
        assert!(said(&definition).contains(&"long-workflow"));
    }
}
