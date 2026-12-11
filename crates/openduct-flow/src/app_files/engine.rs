// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Running an app's action: its request, from the credential and the step's inputs (and, for a list, the page
//! asked for), and what its answer means - the step's result, the records of a page and where the next one is, or
//! why the app refused.

use base64::Engine as _;
use openduct_expr::{Env, Value};
use serde_json::{Value as Json, json};

use super::definition::{Action, AppDef, SignIn, host_matches};
use crate::apps::Credential;
use crate::model::Tree;
use crate::run::HttpRequest;

/// The longest refusal shown from an app's answer.
const SHOWN: usize = 300;

/// The names an app's templates and expressions read.
struct Names {
    input: Value,
    credential: Value,
    page: Value,
}

impl Names {
    fn env(&self) -> Vec<(String, Value)> {
        vec![
            ("input".to_owned(), self.input.clone()),
            ("credential".to_owned(), self.credential.clone()),
            ("page".to_owned(), self.page.clone()),
        ]
    }
}

/// The names a sign-in's own templates read, for a request that is not one of the app's actions (an HTTP step
/// signed in with the app's credential): the credential, and nothing given.
pub(super) fn credential_env(
    sign_in: &SignIn,
    credential: &Credential,
) -> Result<Vec<(String, Value)>, String> {
    Ok(Names {
        input: Value::Null,
        credential: signed_credential(sign_in, credential)?,
        page: Value::Null,
    }
    .env())
}

/// A credential's fields as its sign-in declares them. A field it does not hold - left out, or left empty (the studio
/// keeps no field left blank) - is null, secret or not: an expression can tell that an optional key is not set
/// (`IsBlank`, `has`) and send nothing for it. A test run reads no secret and shows ••• where one would go: each
/// secret of its stand-in (a run with no credential at all), and the token a sign-in gets itself, which a real run
/// fetches before the request is made.
pub(super) fn credential_value(sign_in: &SignIn, credential: &Credential) -> Value {
    let test_run = credential.kind == "test" || credential.fields.values().any(|v| v == crate::apps::MASK);
    let fields: serde_json::Map<String, Json> = sign_in
        .fields
        .iter()
        .filter_map(|f| {
            let v = match credential.fields.get(&f.name).filter(|v| !v.is_empty()) {
                Some(v) => v.clone(),
                None if f.secret && credential.kind == "test" => crate::apps::MASK.to_owned(),
                None if test_run && fetched_first(sign_in, &f.name) => crate::apps::MASK.to_owned(),
                None => return None,
            };
            Some((f.name.clone(), Json::String(v)))
        })
        .collect();
    Value::from_json(&Json::Object(fields))
}

/// Whether `field` is the token a sign-in asks for itself (OAuth, or a name and password traded for one): a real
/// run that has none gets one before the request, so a test run shows where it goes.
fn fetched_first(sign_in: &SignIn, field: &str) -> bool {
    sign_in.oauth2.is_some() && field == "access_token"
}

/// A credential's fields as its sign-in's text reads them: with the token the sign-in makes itself (`jwt:`) as
/// `credential.jwt`, made now. Not for a sign-in that trades that token for another: its requests carry the other.
pub(super) fn signed_credential(sign_in: &SignIn, credential: &Credential) -> Result<Value, String> {
    let fields = credential_value(sign_in, credential);
    let traded = sign_in
        .oauth2
        .as_ref()
        .is_some_and(|o| o.grant == super::definition::Grant::JwtBearer);
    match (&sign_in.jwt, &fields) {
        (Some(jwt), Value::Record(record)) if !traded => {
            let mut with = (**record).clone();
            // A test run reads no secret: nothing is signed, and the request shows where the token would go.
            let unread =
                credential.kind == "test" || credential.fields.values().any(|v| v == crate::apps::MASK);
            let token = if unread {
                crate::apps::MASK.to_owned()
            } else {
                jwt.make(&fields, super::jwt::now())?
            };
            with.insert("jwt".to_owned(), Value::text(token));
            Ok(Value::record(with))
        }
        _ => Ok(fields),
    }
}

/// The sign-in a credential is of: its own kind's, or (a test run's stand-in) the app's first.
pub(super) fn sign_in_of<'a>(app: &'a AppDef, credential: &Credential) -> Result<&'a SignIn, String> {
    if credential.kind == "test" {
        return app
            .sign_ins
            .first()
            .ok_or_else(|| "the app has no sign-in".to_owned());
    }
    app.sign_in(&credential.kind).ok_or_else(|| {
        let kinds: Vec<&str> = app.sign_ins.iter().map(|s| s.id.as_str()).collect();
        format!(
            "a {} credential is not one of {}'s: it takes {}",
            credential.kind,
            app.name,
            kinds.join(" or ")
        )
    })
}

pub(super) fn render(t: &crate::template::Template, names: &[(String, Value)]) -> Result<String, String> {
    let null = Value::Null;
    t.render(&Env {
        value: &null,
        message: &null,
        names,
    })
}

pub(super) fn tree_value(t: &Tree, names: &[(String, Value)]) -> Result<Value, String> {
    let null = Value::Null;
    crate::run::tree(
        t,
        &Env {
            value: &null,
            message: &null,
            names,
        },
    )
}

/// Whether `base` is an address with a host of its own: not empty, and not one whose host is only what a blank made
/// of it (`https://.rocket.chat`).
/// Whether an address goes to one of the app's own hosts.
fn goes_to_its_hosts(app: &AppDef, base: &str) -> bool {
    reqwest::Url::parse(base)
        .ok()
        .and_then(|u| u.host_str().map(|h| app.hosts.iter().any(|p| host_matches(p, h))))
        .unwrap_or(false)
}

fn has_host(base: &str) -> bool {
    reqwest::Url::parse(base)
        .ok()
        .and_then(|u| u.host_str().map(|h| !h.is_empty() && !h.starts_with('.')))
        .unwrap_or(false)
}

/// The text a value is in a query or a form: itself for text, JSON for anything else, nothing for null.
pub(super) fn plain(v: &Json) -> String {
    match v {
        Json::Null => String::new(),
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The request for `action` of `app`, with `credential` and the step's `inputs` (a record); `page` is what the
/// previous page's `next` gave (null for the first): a record of query parameters, or the next page's whole address.
pub fn request(
    app: &AppDef,
    action: &Action,
    credential: &Credential,
    inputs: &Value,
    page: &Value,
) -> Result<HttpRequest, String> {
    request_at(app, action, credential, inputs, page, chrono::Utc::now())
}

/// [`request`], signed (for AWS) at `now`: a recording's own time, so its signature can be recorded.
pub(super) fn request_at(
    app: &AppDef,
    action: &Action,
    credential: &Credential,
    inputs: &Value,
    page: &Value,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<HttpRequest, String> {
    let sign_in = sign_in_of(app, credential)?;
    // An input the action needs that came empty (a value the event did not have) is not sent as nothing - an
    // address such as /forms//responses - but said.
    for input in action.inputs.iter().filter(|i| i.required) {
        let given = match inputs {
            Value::Record(r) => r.get(&input.name),
            _ => None,
        };
        let empty = match given {
            None | Some(Value::Null) => true,
            Some(Value::Text(t)) => t.trim().is_empty(),
            Some(_) => false,
        };
        if empty {
            return Err(format!(
                "{}'s {} needs {} ({}): it came empty",
                app.name, action.label, input.name, input.label
            ));
        }
    }
    let names = Names {
        input: inputs.clone(),
        credential: signed_credential(sign_in, credential).map_err(|e| format!("{}: {e}", app.name))?,
        page: page.clone(),
    }
    .env();
    let way = action.by.iter().find(|(id, _)| *id == sign_in.id).map(|(_, o)| o);
    // Where it goes: a webhook's own address, a base the credential gives (a self-hosted copy), or the app's.
    let (base, from_credential) = match (&sign_in.url_field, &app.base_url_field) {
        // An action on a host of its own: the app's, never the credential's, so it is checked as any of the app's.
        _ if action.base.is_some() => {
            let own = action.base.as_ref().map(|b| render(b, &names)).transpose()?;
            (own.unwrap_or_default().trim_end_matches('/').to_owned(), false)
        }
        (Some(field), _) => (credential.field(field), true),
        (None, Some(field)) if credential.fields.get(field).is_some_and(|b| !b.trim().is_empty()) => {
            (credential.field(field).trim_end_matches('/').to_owned(), true)
        }
        _ => {
            let base = sign_in.base.as_ref().unwrap_or(&app.base);
            let base = render(base, &names)?.trim_end_matches('/').to_owned();
            // A test run's stand-in for an app at its owner's own address (a self-hosted copy, or one made of the
            // credential's fields, as Salesforce's instance) has none, or only the bare shape of one: an address of its
            // own stands in, as its secrets do, and nothing is sent to it.
            if credential.kind == "test"
                && ((app.base_url_field.is_some() && !has_host(&base)) || !goes_to_its_hosts(app, &base))
            {
                (format!("https://{}.example", app.id.replace('_', "-")), true)
            } else {
                (base, false)
            }
        }
    };
    // A test run with no credential at all has no address to read for an app whose address its credential gives
    // (an org's, a site's): it sends nothing, so it stands one in, plainly not real, and shows the request.
    let stand_in = credential.kind == "test"
        && !from_credential
        && !reqwest::Url::parse(&base).is_ok_and(|u| {
            u.host_str()
                .is_some_and(|h| app.hosts.iter().any(|p| host_matches(p, h)))
        });
    let base = if stand_in {
        format!("https://{}.test", app.id)
    } else {
        base
    };
    let url = match (way.and_then(|w| w.url.as_ref()), page) {
        // A next page given as a path (`/v2/orders?cursor=b`) is on the server the list was asked of.
        (_, Value::Text(next)) if next.starts_with('/') && !next.starts_with("//") => {
            let from = way
                .and_then(|w| w.url.as_ref())
                .map(|u| render(u, &names))
                .transpose()?;
            let origin = reqwest::Url::parse(from.as_deref().unwrap_or(&base))
                .map_err(|e| format!("{}: its address is not an address: {e}", app.name))?
                .origin()
                .ascii_serialization();
            format!("{origin}{next}")
        }
        (_, Value::Text(next)) => next.to_string(),
        (Some(u), _) => render(u, &names)?,
        (None, _) => {
            // A webhook's address is the whole of it: the action's path is for the app's own address.
            let path = match (way.and_then(|w| w.path.as_ref()), &sign_in.url_field) {
                (Some(p), _) => render(p, &names)?,
                (None, Some(_)) if action.base.is_none() => String::new(),
                (None, _) => render(&action.path, &names)?,
            };
            format!("{base}{path}")
        }
    };
    // The app's own addresses (and a next page's) go only to its hosts. One the credential gives is its owner's,
    // and is used as it is (in a test run, where secrets read •••, it is not even an address).
    let elsewhere = matches!(page, Value::Text(next) if !next.starts_with('/') || next.starts_with("//"));
    if !stand_in && (!from_credential || elsewhere) {
        let parsed =
            reqwest::Url::parse(&url).map_err(|e| format!("{}: {url:?} is not an address: {e}", app.name))?;
        let host = parsed.host_str().unwrap_or_default().to_owned();
        if !app.hosts.iter().any(|h| host_matches(h, &host)) {
            return Err(format!("{}: {host} is not one of the app's hosts", app.name));
        }
        // An address a kept field begins (the one a sign-in was given for the account) is https, as any is.
        if !super::definition::secure_address(&parsed) {
            return Err(format!("{}: {host} is not asked over https", app.name));
        }
    }
    let mut query: Vec<(String, String)> = Vec::new();
    // A next page the service gave as a whole address already says what it asks: the action's query is not added
    // again (a sign-in's, a key, still is).
    let whole = matches!(page, Value::Text(_));
    let asked = if whole { &[][..] } else { action.query.as_slice() };
    for (k, t) in sign_in.query.iter() {
        let v = render(t, &names)?;
        if !v.is_empty() {
            query.push((k.clone(), v));
        }
    }
    let signed = query.len();
    // A list is sent once for each value and a record field by field (see [`super::query`]); the rest as text.
    for (k, t) in asked {
        let v = t.value(&Env {
            value: &Value::Null,
            message: &Value::Null,
            names: &names,
        })?;
        if matches!(v, Value::List(_) | Value::Record(_)) {
            let v: Json = serde_json::from_str(&v.to_json()).unwrap_or(Json::Null);
            super::query::pairs(k, &v, &mut query).map_err(|e| format!("{}: {e}", app.name))?;
            continue;
        }
        let v = crate::template::as_text(&v);
        if !v.is_empty() {
            query.push((k.clone(), v));
        }
    }
    // A next page's values take the place of the action's own of the same name (Xero's page=1 becomes page=2), never
    // of the sign-in's.
    if let Value::Record(params) = page
        && !action.page_in_body
    {
        for (k, v) in params.iter() {
            let v: Json = serde_json::from_str(&v.to_json()).unwrap_or(Json::Null);
            let mut at = 0;
            query.retain(|(q, _)| {
                at += 1;
                at <= signed || q != k
            });
            query.push((k.clone(), plain(&v)));
        }
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    // A signature of the query as it is sent: after everything that goes in it.
    if let Some(sign) = &sign_in.sign {
        headers.push(
            sign.header(&names, &url, &query)
                .map_err(|e| format!("{}: {e}", app.name))?,
        );
    }
    for (k, t) in &sign_in.headers {
        let v = render(t, &names)?;
        if !v.is_empty() {
            headers.push((k.to_ascii_lowercase(), v));
        }
    }
    if let Some((user, password)) = &sign_in.basic {
        let pair = format!("{}:{}", render(user, &names)?, render(password, &names)?);
        headers.push((
            "authorization".to_owned(),
            format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair)),
        ));
    }
    // The request's own header takes the place of the sign-in's of the same name, and one for this sign-in of the
    // action's: the more particular wins, and a header is never sent twice (a token traded for another - SeaTable's
    // - signs the request that follows). It goes where the request goes: to the app's hosts.
    let extra = way.map_or(&[][..], |w| w.headers.as_slice());
    for (k, t) in action.headers.iter().chain(extra.iter()) {
        let (k, v) = (k.to_ascii_lowercase(), render(t, &names)?);
        if !v.is_empty() {
            headers.retain(|(name, _)| *name != k);
            headers.push((k, v));
        }
    }
    let body = super::body::body(action, way, sign_in, &names, inputs, page)?;
    let mut request = HttpRequest {
        read: !action.write,
        method: action.method.clone(),
        url,
        headers,
        query,
        body,
        timeout: action.timeout,
    };
    // AWS's signature covers all of it: made last.
    if let Some(aws) = &sign_in.aws {
        aws.sign(&names, &mut request, now)
            .map_err(|e| format!("{}: {e}", app.name))?;
    }
    Ok(request)
}

/// What an answer of `action` gave: the step's result, or for a list action the page's records and what the next
/// page is (null for none).
#[derive(Debug)]
pub struct Answer {
    pub result: Value,
    pub items: Vec<Value>,
    pub next: Value,
}

/// A field left empty (an optional input not given) left out, at any depth, not sent as null; a record left empty by
/// that is left out too.
pub(super) fn without_nulls(json: &mut Json) {
    match json {
        Json::Object(fields) => {
            for v in fields.values_mut() {
                without_nulls(v);
            }
            fields.retain(|_, v| !v.is_null() && !matches!(v, Json::Object(o) if o.is_empty()));
        }
        Json::Array(items) => items.iter_mut().for_each(without_nulls),
        _ => {}
    }
}

fn shown(b: &Json) -> String {
    plain(b).chars().take(SHOWN).collect()
}

/// A Link header's addresses by their rel (RFC 8288): `<https://x/orders?page_info=b>; rel="next"` gives
/// `{next: "https://x/orders?page_info=b"}`.
pub(crate) fn links_of(header: Option<&str>) -> Json {
    let mut out = serde_json::Map::new();
    let mut rest = header.unwrap_or("");
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        let url = &rest[open + 1..open + close];
        let after = &rest[open + close + 1..];
        let end = after.find('<').unwrap_or(after.len());
        for param in after[..end].split(';') {
            let param = param.trim().trim_end_matches(',').trim();
            if param.len() > 4 && param[..4].eq_ignore_ascii_case("rel=") {
                for rel in param[4..].trim_matches('"').split_whitespace() {
                    out.entry(rel.to_ascii_lowercase())
                        .or_insert_with(|| Json::String(url.to_owned()));
                }
            }
        }
        rest = &after[end..];
    }
    Json::Object(out)
}

/// Reads an answer (`{status, headers, body}`) to the request made with the step's `inputs` for `page` (what `next`
/// gave; null for the first): what it gave, or why the app refused. Its expressions read `input` as the request's
/// templates do, so a next page may depend on what the step asked for.
pub fn answer(
    app: &AppDef,
    action: &Action,
    credential: &Credential,
    inputs: &Value,
    answer: &Value,
    page: &Value,
) -> Result<Answer, String> {
    let json: Json = serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null);
    let status = json.get("status").and_then(Json::as_u64).unwrap_or(0);
    let body = json.get("body").cloned().unwrap_or(Json::Null);
    // An answer in XML, read into records: when the action says so, or its content type does.
    let xml = action.xml.unwrap_or_else(|| {
        json.pointer("/headers")
            .and_then(Json::as_object)
            .and_then(|h| h.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")))
            .and_then(|(_, v)| v.as_str())
            .is_some_and(super::xml_answer::is_xml)
    });
    let body = match &body {
        Json::String(text) if xml && !text.trim().is_empty() => match super::xml_answer::records(text) {
            Ok(records) => records,
            // Said when the action says its answers are XML - unless the app refused, in words of its own.
            Err(e) if action.xml == Some(true) && status < 400 => return Err(format!("{}: {e}", app.name)),
            Err(_) => body,
        },
        _ => body,
    };
    let value = Value::from_json(&body);
    let way = sign_in_of(app, credential)
        .ok()
        .and_then(|s| action.by.iter().find(|(id, _)| *id == s.id).map(|(_, o)| o));
    // `page` lets a service that says nothing of a next page be read page by page (WooCommerce: page 2 while a page
    // comes back full).
    // Its headers by their names in lowercase, and the addresses its Link header gives by their rel (Shopify's next
    // page is only there).
    let headers: serde_json::Map<String, Json> = json
        .get("headers")
        .and_then(Json::as_object)
        .map(|h| {
            h.iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
                .collect()
        })
        .unwrap_or_default();
    let links = links_of(headers.get("link").and_then(Json::as_str));
    let names = vec![
        ("status".to_owned(), Value::from_json(&json!(status))),
        ("page".to_owned(), page.clone()),
        ("headers".to_owned(), Value::from_json(&Json::Object(headers))),
        ("links".to_owned(), Value::from_json(&links)),
        ("input".to_owned(), inputs.clone()),
    ];
    let env = Env {
        value: &value,
        message: &Value::Null,
        names: &names,
    };
    let error = way
        .and_then(|w| w.error.as_ref())
        .or(action.error.as_ref())
        .or(app.error.as_ref());
    let said = error
        .and_then(|e| e.evaluate(&env).ok())
        .map(|v| crate::template::as_text(&v))
        .filter(|t| !t.trim().is_empty());
    // A refusal the action says means nothing matched: the empty list, and no page after it.
    if action.none_found.as_ref().is_some_and(|n| n.is(status, &env)) {
        return Ok(Answer {
            result: Value::Null,
            items: Vec::new(),
            next: Value::Null,
        });
    }
    if status >= 400 {
        let reason = said.unwrap_or_else(|| {
            body.pointer("/error/message")
                .or_else(|| body.get("message"))
                .or_else(|| body.get("description"))
                .or_else(|| body.get("error"))
                .map_or_else(|| shown(&body), shown)
        });
        return Err(format!(
            "{} answered {status}: {}",
            app.name,
            reason.chars().take(SHOWN).collect::<String>()
        ));
    }
    if let Some(why) = said {
        return Err(format!(
            "{} refused it: {}",
            app.name,
            why.chars().take(SHOWN).collect::<String>()
        ));
    }
    if let Some(items) = &action.items {
        let list = match items.evaluate(&env)? {
            Value::List(l) => l.to_vec(),
            Value::Null => Vec::new(),
            other => vec![other],
        };
        let next = match &action.next {
            Some(n) => n.evaluate(&env)?,
            None => Value::Null,
        };
        return Ok(Answer {
            result: Value::Null,
            items: list,
            next,
        });
    }
    let result = match way.and_then(|w| w.result.as_ref()).or(action.result.as_ref()) {
        Some(r) => r.evaluate(&env)?,
        None => value,
    };
    Ok(Answer {
        result,
        items: Vec::new(),
        next: Value::Null,
    })
}
