// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The security report's checks, each on what it is given: the installation's settings, a workflow, a credential.

use std::collections::BTreeSet;

use openduct_flow::{Credential, Trigger, Workflow};
use serde_json::{Value, json};

use super::{Finding, Severity};
use crate::model::{CredentialRecord, WorkflowRecord};

/// How deep into a definition its addresses are looked for.
const DEEPEST: usize = 32;
/// The most plain addresses a workflow is said to have.
const MOST_PLAIN: usize = 5;

/// The installation's settings a finding may be about.
#[derive(Debug, Clone, Default)]
pub(crate) struct Setup {
    pub public_url: String,
    pub secure_cookies: bool,
    pub allow_private_network: bool,
    pub commands: bool,
    pub shells: bool,
    pub ssh_trust_first_use: bool,
    pub tools_unapproved: bool,
}

fn setting(severity: Severity, code: &'static str, name: &str, text: &str, fix: &str) -> Finding {
    Finding {
        severity,
        code,
        workspace: None,
        target: json!({ "kind": "setting", "name": name }),
        text: text.to_owned(),
        fix: fix.to_owned(),
    }
}

/// Whether `host` is this machine.
fn local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1")
}

/// The host of `url`, when it is `http://` to another machine.
fn plain_host(url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?;
    (parsed.scheme() == "http" && !local(host)).then(|| host.to_owned())
}

pub(crate) fn installation_findings(s: &Setup) -> Vec<Finding> {
    let mut out = Vec::new();
    if let Some(host) = plain_host(&s.public_url) {
        out.push(setting(
            Severity::High,
            "studio-over-http",
            "--studio-url",
            &format!("The studio is reached over plain HTTP at {host}: passwords and session cookies cross the network readable."),
            "Put it behind a proxy that ends TLS, give --studio-url as https://..., and start with --studio-secure-cookies.",
        ));
    } else if s.public_url.starts_with("https://") && !s.secure_cookies {
        out.push(setting(
            Severity::Medium,
            "cookies-not-secure",
            "--studio-secure-cookies",
            "The studio is reached over HTTPS, but its session cookies are not marked Secure: a browser may send them over plain HTTP.",
            "Start OpenDuct with --studio-secure-cookies.",
        ));
    }
    if s.allow_private_network {
        out.push(setting(
            Severity::Medium,
            "private-network",
            "--allow-private-network",
            "Workflows and pipelines may reach this machine's own network: what sits beside OpenDuct, a cloud's metadata service among it.",
            "Start without --allow-private-network, unless a workflow must reach a service beside OpenDuct.",
        ));
    }
    if s.commands {
        let (severity, text) = if s.shells {
            (
                Severity::High,
                "Command steps may run scripts through a shell, which can do whatever the shell can, in every workspace.",
            )
        } else {
            (
                Severity::Medium,
                "Command steps may run the programs named, in every workspace.",
            )
        };
        out.push(setting(
            severity,
            "commands-on",
            "--allow-commands",
            text,
            "Name only the programs every workspace may run, and refuse command and ssh steps by a policy where they are not needed.",
        ));
    }
    if s.tools_unapproved {
        out.push(setting(
            Severity::High,
            "agent-commands-unapproved",
            "--agent-commands-unapproved",
            "Agents run command and ssh tools without a person approving each call: a model decides what runs.",
            "Start without --agent-commands-unapproved.",
        ));
    }
    if s.ssh_trust_first_use {
        out.push(setting(
            Severity::Medium,
            "ssh-trust-first-use",
            "--ssh-trust-first-use",
            "An ssh step keeps whatever host key a server shows first: a server pretending to be it, the first time, is believed.",
            "Put each server's host key in its credential, and start without --ssh-trust-first-use.",
        ));
    }
    out
}

/// The addresses of other machines a definition sends to over plain HTTP: each host once, at most a few.
fn plain_addresses(definition: &Value) -> BTreeSet<String> {
    fn walk(v: &Value, depth: usize, out: &mut BTreeSet<String>) {
        if depth > DEEPEST || out.len() >= MOST_PLAIN {
            return;
        }
        match v {
            Value::Object(map) => {
                for (k, v) in map {
                    if matches!(k.as_str(), "url" | "address" | "endpoint")
                        && let Some(host) = v.as_str().and_then(plain_host)
                    {
                        out.insert(host);
                    }
                    walk(v, depth + 1, out);
                }
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, depth + 1, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(definition, 0, &mut out);
    out
}

/// A workflow's findings: open to anyone, keys written in, plain HTTP, code it runs.
pub(crate) fn workflow_findings(
    workspace: &str,
    record: &WorkflowRecord,
    workflow: &Workflow,
    definition: &Value,
) -> Vec<Finding> {
    let state = if record.active { "on" } else { "off" };
    let found = |severity, code, text: String, fix: &str| Finding {
        severity,
        code,
        workspace: Some(workspace.to_owned()),
        target: json!({ "kind": "workflow", "id": record.id, "name": record.name }),
        text,
        fix: fix.to_owned(),
    };
    let mut out = Vec::new();
    // A webhook that asks nothing of its caller: no token, no credential to check a signature with, no list of
    // addresses it takes calls from. Any one of a workflow's triggers counts.
    let blank = |t: &Option<String>| t.as_deref().is_none_or(|t| t.trim().is_empty());
    let open = workflow.triggers.iter().any(|n| {
        matches!(&n.trigger, Trigger::Webhook { token, credential, allow_from, .. }
            if blank(token) && blank(credential) && allow_from.is_empty())
    });
    if open {
        out.push(found(
            if record.active {
                Severity::High
            } else {
                Severity::Low
            },
            "open-webhook",
            format!(
                "{} ({state}) runs for anyone who knows its webhook's address: it asks for no token, checks no \
                 signature and lists no addresses it takes calls from.",
                record.name
            ),
            "Give its trigger a token callers must send, a credential to check their signature with, or the \
             addresses it takes calls from; and check what arrives before acting on it.",
        ));
    }
    for w in openduct_flow::preflight::warnings(workflow, definition) {
        if w.code == "key-in-step" {
            out.push(found(
                Severity::High,
                "key-in-step",
                format!(
                    "{} has a key or a token written into step {}: everyone who reads the workflow reads it.",
                    record.name,
                    w.step.as_deref().unwrap_or("a step")
                ),
                "Move it into a credential, name the credential in the step, and replace the key: it has been seen.",
            ));
        }
    }
    let hosts = plain_addresses(definition);
    if !hosts.is_empty() {
        let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
        out.push(found(
            Severity::Medium,
            "plain-http",
            format!(
                "{} ({state}) sends to {} over plain HTTP: what it sends can be read and changed on the way.",
                record.name,
                hosts.join(", ")
            ),
            "Use https:// addresses.",
        ));
    }
    let has = |kinds: &[&'static str]| -> Vec<&'static str> {
        kinds
            .iter()
            .filter(|k| workflow.kinds.contains(**k))
            .copied()
            .collect()
    };
    let shell = has(&["command", "ssh"]);
    if !shell.is_empty() {
        out.push(found(
            Severity::Medium,
            "runs-commands",
            format!("{} ({state}) runs commands ({}).", record.name, shell.join(", ")),
            "Make sure no value from an event decides what runs, or refuse these steps by a policy.",
        ));
    }
    let code = has(&["javascript", "python"]);
    if !code.is_empty() {
        out.push(found(
            Severity::Low,
            "runs-code",
            format!(
                "{} ({state}) runs code of its own ({}).",
                record.name,
                code.join(", ")
            ),
            "Review the code as any program; refuse code steps by a policy where they are not needed.",
        ));
    }
    out
}

/// A credential's findings: named nowhere, shared, or sending in the clear.
pub(crate) fn credential_findings(
    record: &CredentialRecord,
    held: Option<&Credential>,
    named: &BTreeSet<String>,
) -> Vec<Finding> {
    let found = |severity, code, text: String, fix: &str| Finding {
        severity,
        code,
        workspace: Some(record.workspace.clone()),
        target: json!({ "kind": "credential", "name": record.name, "credential_kind": record.kind }),
        text,
        fix: fix.to_owned(),
    };
    let mut out = Vec::new();
    // A store of secrets is named by the credentials that read from it; an AI credential, by settings too.
    let named_elsewhere = crate::secret_stores::KINDS.contains(&record.kind.as_str())
        || matches!(record.kind.as_str(), "ai" | "embed");
    if !named.contains(&record.name) && !named_elsewhere {
        out.push(found(
            Severity::Low,
            "credential-unused",
            format!(
                "The credential {} is named by no workflow or pipeline of its workspace.",
                record.name
            ),
            "Remove it if nothing needs it: a key that is not kept cannot leak.",
        ));
    }
    if !record.workspaces.is_empty() || !record.people.is_empty() {
        out.push(found(
            Severity::Low,
            "credential-shared",
            format!(
                "The credential {} is shared with {} workspace(s) and {} person(s).",
                record.name,
                record.workspaces.len(),
                record.people.len()
            ),
            "Share it only as long as they need it.",
        ));
    }
    let field = |name: &str| {
        held.and_then(|c| c.fields.get(name))
            .map(|v| v.trim().to_ascii_lowercase())
    };
    let tls_off = matches!(field("tls").as_deref(), Some("disable" | "false" | "off" | "no"));
    let mail_plain = record.kind == "smtp" && field("security").as_deref() == Some("none");
    let url_plain = field("url").as_deref().and_then(plain_host).is_some();
    if tls_off || mail_plain || url_plain {
        out.push(found(
            Severity::Medium,
            "credential-unencrypted",
            format!(
                "The credential {} connects without TLS: what it sends can be read on the way.",
                record.name
            ),
            "Turn TLS on (tls: require), or give an https:// address.",
        ));
    }
    out
}

/// The credentials a pipeline file names (`secret:NAME` or `secret:NAME.field`).
pub(crate) fn pipeline_names(source: &str) -> Vec<String> {
    openduct_pipeline::Pipeline::parse(source)
        .map(|p| {
            openduct_pipeline::secrets::named(&p)
                .into_iter()
                .map(|n| n.split_once('.').map_or(n.clone(), |(c, _)| c.to_owned()))
                .collect()
        })
        .unwrap_or_default()
}
