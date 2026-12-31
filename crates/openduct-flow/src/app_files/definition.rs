// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's definition (`apps/<id>/app.yaml`), read and checked: every name, host, template and expression - so a
//! mistake is found when the app is loaded, with where it is, not when a workflow first runs it.

use std::collections::BTreeMap;

use openduct_expr::Compiled;
use serde::Deserialize;
use serde_json::Value as Json;

use crate::model::Tree;
use crate::template::{Format, Template};

/// The language an app's templates and expressions are written in.
const LANGUAGE: &str = "cel";
/// The most pages a list action follows unless it says.
const PAGES: u32 = 10;
/// The most pages any list action may follow.
pub(super) const MOST_PAGES: u32 = 100;
/// How long one request of an action may take unless it says, in seconds.
const WAIT: u64 = 30;
/// The longest any action's request may take, in seconds (a service that answers only when its work is done).
const MOST_WAIT: u64 = 300;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppFile {
    /// What is between its fields' `{{` and `}}`: see [`Format`].
    #[serde(default)]
    format: Option<Json>,
    app: String,
    name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    docs: Option<String>,
    #[serde(default)]
    hosts: Vec<String>,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    base_url_field: Option<String>,
    /// Left out by an app that is open to all: its steps name no credential.
    #[serde(default)]
    sign_in: Vec<Json>,
    #[serde(default)]
    default_action: Option<String>,
    /// The action a credential's check asks: one that reads and needs nothing given.
    #[serde(default)]
    check: Option<String>,
    actions: BTreeMap<String, Json>,
    #[serde(default)]
    error: Option<String>,
    // app triggers
    #[serde(default)]
    triggers: BTreeMap<String, Json>,
    /// The header its service takes a request's key in: see [`super::keys`].
    #[serde(default)]
    idempotency_key: Option<Json>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionFile {
    label: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    write: bool,
    #[serde(default)] // app generator: an action that calls an MCP tool names no method
    method: String,
    #[serde(default)]
    path: String,
    /// Its own base address, in place of the app's: another of the app's hosts (an upload server, a search).
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    inputs: Vec<InputFile>,
    #[serde(default)]
    send: Option<Json>,
    /// Fields of a JSON body sent even when they come empty, as an empty record (Dify's `inputs: {}`).
    #[serde(default)]
    keep_empty: Vec<String>,
    #[serde(default)]
    query: BTreeMap<String, String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    items: Option<String>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    max_pages: Option<u32>,
    /// The refusals that mean a list is empty: see [`super::none_found`].
    #[serde(default)]
    none_found: Option<Json>,
    #[serde(default)]
    page_in: Option<String>,
    #[serde(default)]
    timeout: Option<u64>,
    /// A request that follows, asked again until its answer says the work is done: every so many seconds, so
    /// many times at most.
    #[serde(default)]
    until: Option<String>,
    #[serde(default)]
    every: Option<u64>,
    #[serde(default)]
    tries: Option<u32>,
    #[serde(default)]
    error: Option<String>,
    /// What the step is refused with before anything is sent: an expression over its inputs (see [`super::refuse`]).
    #[serde(default)]
    refuse: Option<String>,
    #[serde(default)]
    by: BTreeMap<String, Json>,
    // app generator: what the step's result holds, and the tool of the app's MCP server it calls instead.
    #[serde(default)]
    output: Option<serde_json::Map<String, Json>>,
    #[serde(default)]
    mcp: Option<String>,
    /// messaging: requests made after this one, each reading what the one before gave (`input.previous`).
    #[serde(default)]
    then: Vec<Json>,
    /// `file`: the answer is a file the run keeps (a voice note, a recording, a document).
    #[serde(default)]
    response: Option<String>,
    /// `email`: it sends e-mail, to its inputs marked as recipients ([`crate::sending`]).
    #[serde(default)]
    sends: Option<String>,
    /// Rows by column names: the header read first, the record put in its order ([`super::header_row`]).
    #[serde(default)]
    header_row: Option<Json>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputFile {
    name: String,
    label: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    description: String,
    #[serde(default)]
    kind: Option<String>,
    /// The send guard: whom it names - `phone`, `email`, `chat` or `attendees` (see [`crate::send_guard`]).
    #[serde(default)]
    recipient: Option<String>,
    /// The send guard: true has the service tell the people the action names (a calendar's invitations).
    #[serde(default)]
    notifies: bool,
    #[serde(default)]
    one_line: Json, // what a line break in it comes to ([`super::one_line`])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OverrideFile {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    send: Option<Json>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    refuse: Option<String>,
}

/// An app: what it is, how a credential of it signs in, and what it can do.
#[derive(Debug)]
pub struct AppDef {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub docs: Option<String>,
    /// The only hosts its own addresses may name (`*.zendesk.com` for any of its subdomains).
    pub hosts: Vec<String>,
    pub base_url: String,
    /// `base_url` as a field: a formula may name the credential's fields
    /// (`https://{{ credential.shop }}.myshopify.com`).
    pub base: Template,
    /// A credential field that, given, replaces `base_url` (a self-hosted copy, or a stand-in in tests).
    pub base_url_field: Option<String>,
    pub sign_ins: Vec<SignIn>,
    /// It has no sign-in at all (its definition writes none): a step of it names no credential, and its requests
    /// carry nothing of one.
    pub open: bool,
    pub default_action: Option<String>,
    /// The action a credential's check asks (`check:`): it reads, and needs nothing given.
    pub check: Option<String>,
    pub actions: Vec<(String, Action)>,
    pub error: Option<Compiled>,
    /// What starts a workflow from the app: polls and webhooks (see [`super::triggers`]).
    pub triggers: Vec<(String, super::triggers::TriggerDef)>,
    /// The header its service honours a request's key in, where its documentation says so ([`super::keys`]).
    pub idempotency: Option<super::keys::KeyHeader>,
    /// Where it was read from, for messages.
    pub source: String,
}

/// One way a credential of the app signs in.
#[derive(Debug)]
pub struct SignIn {
    /// The credential's kind.
    pub id: String,
    pub label: String,
    pub fields: Vec<Field>,
    /// The fields a person gives: those the definition writes, not those OpenDuct keeps beside them (a token).
    pub asked: Vec<String>,
    pub headers: Vec<(String, Template)>,
    pub query: Vec<(String, Template)>,
    /// Fields added to each request's body, JSON or a form: a key a service takes there (Vero's `auth_token`).
    pub body: Vec<(String, Template)>,
    /// A signature of each request's query, in a header (Unleashed).
    pub sign: Option<super::request_sign::QuerySign>,
    /// Each request signed with AWS Signature Version 4.
    pub aws: Option<super::aws_sign::AwsSign>,
    pub basic: Option<(Template, Template)>,
    /// A field that is the whole address requests go to (a webhook's URL).
    pub url_field: Option<String>,
    /// Its own base address, in place of the app's (a sandbox, say).
    pub base: Option<Template>,
    pub(super) base_source: Option<String>,
    pub oauth2: Option<OAuth2>,
    /// A signed token it makes itself from a key the credential holds: read as `credential.jwt`, or (grant
    /// `jwt_bearer`) traded for an access token.
    pub jwt: Option<super::jwt::Jwt>,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub secret: bool,
    pub optional: bool,
}

/// How an OAuth 2.0 sign-in gets its token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grant {
    /// A person signs in at the vendor (Connect in the studio), through the install's own registration with it; the
    /// token is refreshed as it runs out.
    AuthorizationCode,
    /// The credential's own client id and secret are traded for a token (PayPal and the like).
    ClientCredentials,
    /// A token the sign-in signs itself (`jwt:`) is traded for an access token (a Google service account).
    JwtBearer,
    /// The app is asked for a token with what the credential holds - a name and a password (`login:`).
    Login,
}

#[derive(Debug)]
pub struct OAuth2 {
    pub grant: Grant,
    /// Where a person signs in (authorization code).
    pub authorize: String,
    pub token: String,
    /// A token address that names the credential's fields (a store's own: Shopify, Zendesk; an instance's), and
    /// the address a person signs in at when it does. Once filled in each is one of `hosts` - the app's - or the
    /// address the credential itself gives in its `own` field.
    pub(crate) token_named: Option<Template>,
    pub(crate) authorize_named: Option<Template>,
    pub(crate) hosts: Vec<String>,
    pub(crate) own: Option<String>,
    /// The client a person signs in through is the credential's own (`client_id`, `client_secret`: registered at
    /// the instance), not the install's registration with the vendor.
    pub own_client: bool,
    pub scopes: Vec<String>,
    pub extra: Vec<(String, String)>,
    /// How the client id and secret go to the token address: in the form (`body`) or as HTTP basic (`basic`).
    pub client_basic: bool,
    /// The name the vendor gives the client's id where a person signs in and in the token address's form:
    /// `client_id`, as OAuth 2.0 says, or the vendor's own (TikTok's `client_key`).
    pub client_id_name: String,
    /// Values the vendor's callback gives beside the code, kept in the credential: (field, the callback's name).
    pub callback_fields: Vec<(String, String)>,
    /// A request made once connected (with the new token), and what of its answer is kept: (field, expression).
    pub after_connect: Option<(String, Vec<(String, Compiled)>)>,
    /// What of each token answer is kept in the credential beside the token: (field, expression over the answer) -
    /// the address the account's requests go to (Pipedrive's `api_domain`, Salesforce's `instance_url`).
    pub keep: Vec<(String, Compiled)>,
    /// What the install's registration with the vendor holds beside its client id and secret (Google Ads'
    /// developer token): read by the sign-in's text as the credential's fields are, and kept in no credential.
    pub registration_fields: Vec<Field>,
    /// The token address takes its names and values as JSON, not as the form OAuth 2.0 says (Raindrop.io).
    pub json_body: bool,
    /// What the vendor is given as `redirect_uri`, in place of OpenDuct's callback address (eBay's RuName).
    pub(crate) redirect_uri: Option<Template>,
    /// How the app is asked for a token, for [`Grant::Login`].
    pub(crate) login: Option<super::login::Login>,
}

/// The fields a sign-in by OAuth keeps its token in, managed by OpenDuct.
pub const TOKEN_FIELDS: &[&str] = &["access_token", "refresh_token", "expires_at"];

/// Whether `url` may be one of an app's own addresses: https, or http to this machine (a stand-in in tests).
pub(crate) fn secure_address(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        || (url.scheme() == "http"
            && url.host_str().is_some_and(|h| {
                h == "localhost" || crate::effects::literal_ip(h).is_some_and(|ip| ip.is_loopback())
            }))
}

/// What a request's body is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    Json,
    Form,
    None,
    /// messaging: the bytes of `send` as they are - text, or a run's file.
    Raw,
    /// A form's parts (`multipart/form-data`): `send`'s fields, text or a run's file each.
    Multipart,
}

/// Something the app can do: one request (or a list of them, page after page).
#[derive(Debug)]
pub struct Action {
    pub label: String,
    pub description: String,
    /// It changes something: a preview shows it and does not send it.
    pub write: bool,
    pub method: String,
    pub path: Template,
    /// Its own base address, in place of the app's and the credential's: on another of the app's hosts.
    pub base: Option<Template>,
    pub(super) base_source: Option<String>,
    pub body: BodyKind,
    pub inputs: Vec<Input>,
    pub send: Option<Tree>,
    pub query: Vec<(String, Template)>,
    pub headers: Vec<(String, Template)>,
    pub result: Option<Compiled>,
    pub items: Option<Compiled>,
    pub next: Option<Compiled>,
    pub max_pages: u32,
    /// The refusals of a list's service that mean nothing matched: an empty list, not a failed step.
    pub none_found: Option<super::none_found::NoneFound>,
    /// Where a next page's values go: the query (most services), or the JSON body (Notion).
    pub page_in_body: bool,
    /// How long one request may take: 30 seconds, or what the action says (a service that answers when its work is
    /// done, such as Apify's run-and-wait).
    pub timeout: std::time::Duration,
    /// A request that follows another, asked again until its result says the work is done.
    pub wait: Option<Wait>,
    pub error: Option<Compiled>,
    /// The words the step is refused with before anything is sent, worked out of its inputs (a file larger than the
    /// service takes), or null.
    pub refuse: Option<Compiled>,
    /// What differs for a credential of one sign-in or another.
    pub by: Vec<(String, Override)>,
    /// What the step's result holds - for a list, each record - field by field, with its kind.
    pub output: Vec<(String, String)>,
    /// The tool of the app's MCP server the action calls, in place of a request.
    pub mcp: Option<String>,
    /// messaging: requests made after this one, in order, each reading the step's inputs and `input.previous` (what
    /// the request before gave): an upload that takes three (Slack's). The last one's result is the step's.
    pub then: Vec<Action>,
    /// The answer is a file the run keeps, passed on by reference as an HTTP step's is (`response: file`).
    pub file: bool,
    /// Whether the answer is read as XML: always (`response: xml`), never (`response: text`), or - none - when its
    /// content type says it is.
    pub xml: Option<bool>,
    /// Fields of a JSON body sent as an empty record when they come empty, each by its names from the top.
    pub keep_empty: Vec<Vec<String>>,
    /// It sends e-mail to the inputs marked as recipients: sent once with `once`, never to a suppressed address.
    pub sends_email: bool,
    /// A row given as a record of column names, put in the order its header row has ([`super::header_row`]).
    pub header_row: Option<Box<super::header_row::HeaderRow>>,
}

impl Action {
    /// Whether a credential's check may ask it: it reads, needs nothing given, answers at once (no wait, no steps
    /// after it), and is not a file or another server's tool.
    #[must_use]
    pub fn checks(&self) -> bool {
        !self.write
            && self.mcp.is_none()
            && !self.file
            && self.wait.is_none()
            && self.then.is_empty()
            && self.header_row.is_none()
            && self.inputs.iter().all(|i| !i.required)
    }
}

/// How a request that follows waits on a job: asked every `every`, at most `tries` times, until `until` is true of
/// its result.
#[derive(Debug)]
pub struct Wait {
    pub until: Compiled,
    pub every: std::time::Duration,
    pub tries: u32,
}

/// The longest an action waits on a job in all, in seconds.
const MOST_WAITED: u64 = 600;

fn wait_of(a: &ActionFile, at: &str) -> Result<Option<Wait>, String> {
    let Some(until) = expression(a.until.as_ref(), &format!("{at}.until"))? else {
        if a.every.is_some() || a.tries.is_some() {
            return Err(format!(
                "{at}.until: what says the work is done, for every and tries"
            ));
        }
        return Ok(None);
    };
    if until.names().iter().any(|n| n == "credential") {
        return Err(format!(
            "{at}.until: reads credential, which means nothing here: it reads the request's result (value)"
        ));
    }
    let (every, tries) = (a.every.unwrap_or(5), a.tries.unwrap_or(30));
    if every == 0 || every > 60 {
        return Err(format!("{at}.every: 1 to 60 seconds"));
    }
    if tries == 0 || u64::from(tries) * every > MOST_WAITED {
        return Err(format!(
            "{at}.tries: at least 1, and with every no more than {MOST_WAITED} seconds in all"
        ));
    }
    Ok(Some(Wait {
        until,
        every: std::time::Duration::from_secs(every),
        tries,
    }))
}

#[derive(Debug)]
pub struct Input {
    pub name: String,
    pub label: String,
    pub required: bool,
    pub description: String,
    pub kind: String,
    /// The person it names, for the send guard: a phone number, an e-mail address, a chat, a calendar's attendees.
    pub recipient: Option<crate::send_guard::Kind>,
    /// It has the service tell the people named (a calendar's invitations): the send guard turns it off.
    pub notifies: bool,
    pub one_line: Option<super::one_line::OneLine>, // what a line break in it comes to
}

/// What an action does differently for one sign-in.
#[derive(Debug, Default)]
pub struct Override {
    pub url: Option<Template>,
    pub path: Option<Template>,
    pub send: Option<Tree>,
    pub headers: Vec<(String, Template)>,
    pub result: Option<Compiled>,
    pub error: Option<Compiled>,
    pub refuse: Option<Compiled>,
}

pub(super) fn named(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && name.starts_with(|c: char| c.is_ascii_lowercase())
}

pub(super) fn template(source: &str, at: &str, format: Format) -> Result<Template, String> {
    Template::read(source, LANGUAGE, format).map_err(|e| format!("{at}: {e}"))
}

pub(super) fn expression(source: Option<&String>, at: &str) -> Result<Option<Compiled>, String> {
    source
        .map(|s| openduct_expr::compile(LANGUAGE, s).map_err(|e| format!("{at}: {e}")))
        .transpose()
}

pub(super) fn templates(
    map: &BTreeMap<String, String>,
    at: &str,
    format: Format,
) -> Result<Vec<(String, Template)>, String> {
    map.iter()
        .map(|(k, v)| Ok((k.clone(), template(v, &format!("{at}.{k}"), format)?)))
        .collect()
}

pub(super) fn tree(source: &Json, at: &str, format: Format) -> Result<Tree, String> {
    Ok(match source {
        Json::String(s) => Tree::Template(template(s, at, format)?),
        Json::Array(items) => Tree::List(
            items
                .iter()
                .enumerate()
                .map(|(i, v)| tree(v, &format!("{at}[{i}]"), format))
                .collect::<Result<_, _>>()?,
        ),
        Json::Object(fields) => Tree::Record(
            fields
                .iter()
                .map(|(k, v)| Ok((k.clone(), tree(v, &format!("{at}.{k}"), format)?)))
                .collect::<Result<_, String>>()?,
        ),
        other => Tree::Literal(other.clone()),
    })
}

/// Whether `host` is one `pattern` names: exactly, or (`*.example.com`) any subdomain of it.
pub(crate) fn host_matches(pattern: &str, host: &str) -> bool {
    let (pattern, host) = (pattern.to_ascii_lowercase(), host.to_ascii_lowercase());
    match pattern.strip_prefix("*.") {
        Some(domain) => host.ends_with(&format!(".{domain}")),
        None => pattern == host,
    }
}

fn parse<T: serde::de::DeserializeOwned>(json: &Json, at: &str) -> Result<T, String> {
    serde_json::from_value(json.clone()).map_err(|e| format!("{at}: {e}"))
}

impl AppDef {
    /// Reads and checks an app's definition (YAML); `source` is where it came from, said in every message.
    pub fn parse(text: &str, source: &str) -> Result<Self, String> {
        let json = crate::yaml::to_json(text).map_err(|e| format!("{source}: {e}"))?;
        let at = |rest: &str| format!("{source}: {rest}");
        let file: AppFile = parse(&json, source)?;
        let format = Format::read(file.format.as_ref()).map_err(|e| at(&e))?;
        if !named(&file.app) {
            return Err(at(&format!(
                "app: {:?} is a name of lowercase letters, digits and '_', at most 40",
                file.app
            )));
        }
        if file.name.trim().is_empty() {
            return Err(at("name: the app's name, as people know it"));
        }
        let mut sign_ins = Vec::new();
        for (i, s) in file.sign_in.iter().enumerate() {
            let here = format!("sign_in[{i}]");
            let s: super::sign_in_def::SignInFile = parse(s, &at(&here))?;
            sign_ins.push(super::sign_in_def::sign_in(s, &at(&here), format)?);
        }
        // An app open to all writes no sign-in. It still has a credential kind of its own name, which holds
        // nothing: what a trigger names, and what a step may name.
        let open = sign_ins.is_empty();
        if open {
            sign_ins.push(super::sign_in_def::none(&file.app));
        }
        // An address a sign-in fills in from the credential is checked against the app's hosts, or the address
        // the credential itself gives (a server of one's own).
        for s in &mut sign_ins {
            let own = s.url_field.clone().or_else(|| {
                file.base_url_field
                    .clone()
                    .filter(|f| s.fields.iter().any(|x| &x.name == f))
            });
            if let Some(o) = s
                .oauth2
                .as_mut()
                .filter(|o| o.token_named.is_some() || o.authorize_named.is_some() || o.login.is_some())
            {
                if file.hosts.is_empty() && own.is_none() {
                    return Err(at(&format!(
                        "hosts: sign_in {}'s token address is checked against them, or an address the credential gives",
                        s.id
                    )));
                }
                o.hosts.clone_from(&file.hosts);
                o.own = own;
            }
        }
        let mut seen = Vec::new();
        for s in &sign_ins {
            if seen.contains(&s.id) {
                return Err(at(&format!("sign_in: {} is named twice", s.id)));
            }
            seen.push(s.id.clone());
        }
        // A webhook's address, or a self-hosted service's (WooCommerce: the store's own), is the credential's alone.
        let by_url = sign_ins.iter().all(|s| s.url_field.is_some())
            || (file.base_url.is_empty() && file.base_url_field.is_some());
        if !by_url {
            if file.hosts.is_empty() {
                return Err(at("hosts: the hosts its addresses name, such as api.example.com"));
            }
            check_base(&file.base_url, &file.hosts, &at("base_url"))?;
            for s in &sign_ins {
                if let Some(b) = &s.base_source {
                    check_base(b, &file.hosts, &at(&format!("sign_in {}: base_url", s.id)))?;
                }
            }
        }
        if let Some(field) = &file.base_url_field
            && !sign_ins.iter().any(|s| s.fields.iter().any(|f| &f.name == field))
        {
            return Err(at(&format!("base_url_field: no sign-in has a field {field}")));
        }
        let ids: Vec<String> = sign_ins.iter().map(|s| s.id.clone()).collect();
        let mut actions = Vec::new();
        for (name, a) in &file.actions {
            let here = at(&format!("actions.{name}"));
            if !named(name) {
                return Err(format!(
                    "{here}: an action's name is lowercase letters, digits and '_'"
                ));
            }
            let a: ActionFile = parse(a, &here)?;
            let read = action(a, &here, &ids, format)?;
            if read.wait.is_some() {
                return Err(format!(
                    "{here}.until: for a request that follows (then:): the action's own starts the work"
                ));
            }
            // An action's own address is another of the app's hosts, as the app's own is one of them.
            for a in std::iter::once(&read).chain(&read.then) {
                if let Some(base) = &a.base_source {
                    if file.hosts.is_empty() {
                        return Err(format!(
                            "{here}.base_url: needs hosts, the only ones its addresses may name"
                        ));
                    }
                    check_base(base, &file.hosts, &format!("{here}.base_url"))?;
                }
            }
            actions.push((name.clone(), read));
        }
        if actions.is_empty() {
            return Err(at("actions: what the app can do"));
        }
        let triggers = super::triggers::read(&file.triggers, &at, &sign_ins, &actions, format)?; // app triggers
        super::mcp_action::check_app(&sign_ins, &actions, &at)?; // app generator
        if let Some(d) = &file.default_action
            && !actions.iter().any(|(n, _)| n == d)
        {
            return Err(at(&format!("default_action: there is no action {d}")));
        }
        if let Some(c) = &file.check
            && !actions.iter().any(|(n, a)| n == c && a.checks())
        {
            return Err(at(&format!(
                "check: {c} is not an action that reads and needs nothing given"
            )));
        }
        let idempotency = super::keys::KeyHeader::read(file.idempotency_key.as_ref(), &at(""), &actions)?;
        Ok(Self {
            idempotency,
            id: file.app,
            name: file.name,
            category: file.category,
            description: file.description,
            docs: file.docs,
            hosts: file.hosts,
            base: template(file.base_url.trim_end_matches('/'), &at("base_url"), format)?,
            base_url: file.base_url.trim_end_matches('/').to_owned(),
            base_url_field: file.base_url_field,
            sign_ins,
            open,
            default_action: file.default_action,
            check: file.check,
            actions,
            error: expression(file.error.as_ref(), &at("error"))?,
            triggers,
            source: source.to_owned(),
        })
    }

    /// The action a credential's check asks: its own `check`, else the first that reads and needs nothing given.
    #[must_use]
    pub fn check_action(&self) -> Option<(&str, &Action)> {
        match &self.check {
            Some(c) => self.actions.iter().find(|(n, _)| n == c),
            None => self.actions.iter().find(|(_, a)| a.checks()),
        }
        .map(|(n, a)| (n.as_str(), a))
    }

    /// The action called `name`, or the app's default when there is none.
    pub fn action(&self, name: Option<&str>) -> Option<(&str, &Action)> {
        let name = name.or(self.default_action.as_deref())?;
        self.actions
            .iter()
            .find(|(n, _)| n == name)
            .map(|(n, a)| (n.as_str(), a))
    }

    /// Its sign-in for a credential of `kind`.
    pub fn sign_in(&self, kind: &str) -> Option<&SignIn> {
        self.sign_ins.iter().find(|s| s.id == kind)
    }

    /// The trigger called `name`, or its only one when there is no name.
    pub fn trigger(&self, name: Option<&str>) -> Option<(&str, &super::triggers::TriggerDef)> {
        match name {
            Some(name) => self.triggers.iter().find(|(n, _)| n == name),
            None if self.triggers.len() == 1 => self.triggers.first(),
            None => None,
        }
        .map(|(n, t)| (n.as_str(), t))
    }
}

/// A base address: https (or http to this machine) on the app's hosts. One with `{{ }}` in it (it names a credential's field)
/// is checked for its form here and for its host as each request is made.
fn check_base(base: &str, hosts: &[String], at: &str) -> Result<(), String> {
    if crate::template::is_worked_out(base) {
        // One that begins with a field (an address the sign-in was given, kept in the credential) is checked whole
        // as each request is made: https, and one of the app's hosts.
        if !(base.starts_with("https://")
            || base.starts_with("{{")
            || base.starts_with("http://localhost")
            || base.starts_with("http://127.0.0.1"))
        {
            return Err(format!("{at}: is an https:// address"));
        }
        return Ok(());
    }
    let parsed = reqwest::Url::parse(base).map_err(|e| format!("{at}: {base:?} is not an address: {e}"))?;
    if !secure_address(&parsed) {
        return Err(format!("{at}: is an https:// address"));
    }
    let host = parsed.host_str().unwrap_or_default();
    if !hosts.iter().any(|h| host_matches(h, host)) {
        return Err(format!("{at}: {host} is not among its hosts"));
    }
    Ok(())
}

/// An action's (or a trigger's) inputs as written, checked: their names and kinds, none twice.
pub(super) fn inputs_of(files: &[Json], at: &str) -> Result<Vec<Input>, String> {
    let files: Vec<InputFile> = files
        .iter()
        .enumerate()
        .map(|(i, f)| parse(f, &format!("{at}.inputs[{i}]")))
        .collect::<Result<_, _>>()?;
    inputs_from(files, at)
}

/// An action written as JSON (a trigger's own request), read as the app's actions are.
pub(super) fn action_of(
    json: &Json,
    at: &str,
    sign_ins: &[String],
    format: Format,
) -> Result<Action, String> {
    action(parse(json, at)?, at, sign_ins, format)
}

fn inputs_from(files: Vec<InputFile>, at: &str) -> Result<Vec<Input>, String> {
    let mut inputs: Vec<Input> = Vec::new();
    for i in files {
        if !named(&i.name) {
            return Err(format!(
                "{at}.inputs: {:?} is lowercase letters, digits and '_'",
                i.name
            ));
        }
        if i.name == "credential" || i.name == "action" {
            return Err(format!("{at}.inputs: {} is the step's own setting", i.name));
        }
        if inputs.iter().any(|x| x.name == i.name) {
            return Err(format!("{at}.inputs: {} is named twice", i.name));
        }
        let kind = i.kind.unwrap_or_else(|| "text".to_owned());
        if !matches!(kind.as_str(), "text" | "number" | "boolean" | "list" | "record") {
            return Err(format!(
                "{at}.inputs.{}: kind is text, number, boolean, list or record",
                i.name
            ));
        }
        let here = format!("{at}.inputs.{}", i.name);
        let recipient = crate::send_guard::recipients::marked(i.recipient.as_deref(), &here)?;
        inputs.push(Input {
            name: i.name,
            label: i.label,
            required: i.required,
            description: i.description,
            kind,
            recipient,
            notifies: i.notifies,
            one_line: super::one_line::OneLine::read(&i.one_line, &here)?,
        });
    }
    Ok(inputs)
}

fn action(a: ActionFile, at: &str, sign_ins: &[String], format: Format) -> Result<Action, String> {
    let method = super::mcp_action::method_of(a.mcp.as_deref(), &a.method, at)?; // app generator
    if !super::body::method_named(&method) {
        return Err(format!(
            "{at}.method: GET, POST, PUT, PATCH, DELETE or another the service takes, in capitals (WebDAV's \
             PROPFIND, MKCOL, MOVE, COPY) - not CONNECT or TRACE"
        ));
    }
    let body = match a.body.as_deref() {
        None | Some("json") => BodyKind::Json,
        Some("form") => BodyKind::Form,
        Some("none") => BodyKind::None,
        Some("raw") => BodyKind::Raw, // messaging
        Some("multipart") => BodyKind::Multipart,
        Some(other) => {
            return Err(format!(
                "{at}.body: json, form, multipart, raw or none, not {other:?}"
            ));
        }
    };
    let wait = wait_of(&a, at)?;
    let then = super::follow_ups::read(&a.then, at, &a.label, a.write, sign_ins, format)?; // messaging
    if !then.is_empty() && a.items.is_some() {
        return Err(format!(
            "{at}.then: a list's pages are not followed by other requests"
        ));
    }
    let inputs = inputs_from(a.inputs, at)?;
    if a.header_row.is_some() && (a.items.is_some() || !a.then.is_empty() || a.mcp.is_some()) {
        return Err(format!(
            "{at}.header_row: for an action of one request, not a list's pages or then:"
        ));
    }
    let header_row = super::header_row::read(
        a.header_row.as_ref(),
        at,
        (&a.label, a.write),
        &inputs,
        sign_ins,
        format,
    )?;
    let sends_email = match a.sends.as_deref() {
        None => false,
        Some("email")
            if a.write
                && inputs
                    .iter()
                    .any(|i| i.recipient == Some(crate::send_guard::Kind::Email)) =>
        {
            true
        }
        Some("email") => {
            return Err(format!(
                "{at}.sends: an action that sends e-mail is a write, with its recipients' inputs marked \
                 recipient: email"
            ));
        }
        Some(other) => return Err(format!("{at}.sends: email, not {other:?}")),
    };
    let max_pages = a.max_pages.unwrap_or(PAGES);
    if max_pages == 0 || max_pages > MOST_PAGES {
        return Err(format!("{at}.max_pages: 1 to {MOST_PAGES}"));
    }
    let page_in_body = match a.page_in.as_deref() {
        None | Some("query") => false,
        Some("body") => true,
        Some(other) => return Err(format!("{at}.page_in: query or body, not {other:?}")),
    };
    if a.next.is_some() && a.items.is_none() {
        return Err(format!("{at}.next: pages need items, the records of each"));
    }
    let (file, xml) = match a.response.as_deref() {
        None => (false, None),
        Some("file") if a.items.is_none() && a.then.is_empty() => (true, None),
        Some("file") => {
            return Err(format!(
                "{at}.response: a file is one answer, not pages or requests after it"
            ));
        }
        Some("xml") => (false, Some(true)),
        Some("text") => (false, Some(false)),
        Some(other) => return Err(format!("{at}.response: file, xml or text, not {other:?}")),
    };
    let timeout = a.timeout.unwrap_or(WAIT);
    if timeout == 0 || timeout > MOST_WAIT {
        return Err(format!("{at}.timeout: 1 to {MOST_WAIT} seconds"));
    }
    let mut by = Vec::new();
    for (id, o) in &a.by {
        if !sign_ins.contains(id) {
            return Err(format!("{at}.by.{id}: there is no sign-in {id}"));
        }
        let here = format!("{at}.by.{id}");
        let o: OverrideFile = parse(o, &here)?;
        by.push((
            id.clone(),
            Override {
                url: o
                    .url
                    .as_deref()
                    .map(|u| template(u, &format!("{here}.url"), format))
                    .transpose()?,
                path: o
                    .path
                    .as_deref()
                    .map(|p| template(p, &format!("{here}.path"), format))
                    .transpose()?,
                send: o
                    .send
                    .as_ref()
                    .map(|s| tree(s, &format!("{here}.send"), format))
                    .transpose()?,
                headers: templates(&o.headers, &format!("{here}.headers"), format)?,
                result: expression(o.result.as_ref(), &format!("{here}.result"))?,
                error: expression(o.error.as_ref(), &format!("{here}.error"))?,
                refuse: expression(o.refuse.as_ref(), &format!("{here}.refuse"))?,
            },
        ));
    }
    let action = Action {
        label: a.label,
        description: a.description,
        write: a.write,
        method,
        path: template(&a.path, &format!("{at}.path"), format)?,
        base: a
            .base_url
            .as_deref()
            .map(|b| template(b.trim_end_matches('/'), &format!("{at}.base_url"), format))
            .transpose()?,
        base_source: a.base_url,
        body,
        inputs,
        send: a
            .send
            .as_ref()
            .map(|s| tree(s, &format!("{at}.send"), format))
            .transpose()?,
        query: templates(&a.query, &format!("{at}.query"), format)?,
        headers: templates(&a.headers, &format!("{at}.headers"), format)?,
        result: expression(a.result.as_ref(), &format!("{at}.result"))?,
        items: expression(a.items.as_ref(), &format!("{at}.items"))?,
        next: expression(a.next.as_ref(), &format!("{at}.next"))?,
        max_pages,
        none_found: super::none_found::read(
            a.none_found.as_ref(),
            &format!("{at}.none_found"),
            a.items.is_some(),
        )?,
        page_in_body,
        timeout: std::time::Duration::from_secs(timeout),
        wait,
        error: expression(a.error.as_ref(), &format!("{at}.error"))?,
        refuse: expression(a.refuse.as_ref(), &format!("{at}.refuse"))?,
        by,
        output: super::quality::output_of(a.output.as_ref(), at)?, // app generator
        mcp: a.mcp,
        then, // messaging
        file,
        xml,
        keep_empty: Vec::new(),
        sends_email,
        header_row: header_row.map(Box::new),
    };
    super::reads::action(&action, at)?;
    let keep_empty = super::body::keep_empty(&a.keep_empty, &action, &format!("{at}.keep_empty"))?;
    Ok(Action { keep_empty, ..action })
}
