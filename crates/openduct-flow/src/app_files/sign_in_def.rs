// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's `sign_in:` entries as its definition writes them, read and checked into [`SignIn`]s: the credential's
//! fields, what goes on each request, and how a token is got and kept.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::definition::{
    Field, Grant, OAuth2, SignIn, TOKEN_FIELDS, expression, named, secure_address, template, templates,
};
use crate::template::{Format, is_worked_out};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SignInFile {
    id: String,
    label: String,
    #[serde(default)]
    fields: Vec<FieldFile>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    query: BTreeMap<String, String>,
    #[serde(default)]
    body: BTreeMap<String, String>,
    #[serde(default)]
    sign: Option<super::request_sign::SignFile>,
    #[serde(default)]
    aws: Option<super::aws_sign::AwsFile>,
    #[serde(default)]
    basic: Option<BasicFile>,
    #[serde(default)]
    url_field: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    oauth2: Option<OAuth2File>,
    #[serde(default)]
    jwt: Option<super::jwt::JwtFile>,
    #[serde(default)]
    login: Option<super::login::LoginFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldFile {
    name: String,
    label: String,
    #[serde(default)]
    secret: bool,
    #[serde(default)]
    optional: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BasicFile {
    username: String,
    /// Left out for a vendor that takes a key as the user name and no password.
    #[serde(default)]
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OAuth2File {
    #[serde(default)]
    grant: Option<String>,
    #[serde(default)]
    authorize: Option<String>,
    token: String,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    extra: BTreeMap<String, String>,
    #[serde(default)]
    client_auth: Option<String>,
    #[serde(default)]
    client_id_name: Option<String>,
    #[serde(default)]
    callback_fields: BTreeMap<String, String>,
    #[serde(default)]
    after_connect: Option<AfterConnectFile>,
    #[serde(default)]
    keep: BTreeMap<String, String>,
    #[serde(default)]
    token_body: Option<String>,
    #[serde(default)]
    registration: Vec<FieldFile>,
    #[serde(default)]
    redirect_uri: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AfterConnectFile {
    url: String,
    keep: BTreeMap<String, String>,
}

/// The sign-in of an app that has none: a credential kind of the app's own name, which holds nothing.
pub(super) fn none(app: &str) -> SignIn {
    SignIn {
        id: app.to_owned(),
        label: "No sign-in: it is open to all".to_owned(),
        fields: Vec::new(),
        asked: Vec::new(),
        headers: Vec::new(),
        query: Vec::new(),
        body: Vec::new(),
        sign: None,
        aws: None,
        basic: None,
        url_field: None,
        base: None,
        base_source: None,
        oauth2: None,
        jwt: None,
    }
}

pub(super) fn sign_in(s: SignInFile, at: &str, format: Format) -> Result<SignIn, String> {
    if !named(&s.id) {
        return Err(format!(
            "{at}.id: a credential kind's name is lowercase letters, digits and '_'"
        ));
    }
    if s.oauth2.is_some() && s.login.is_some() {
        return Err(format!(
            "{at}.login: a sign-in gets its token one way: oauth2, or login"
        ));
    }
    // AWS's signature is the request's whole sign-in: no token, password or other signature beside it.
    if s.aws.is_some()
        && (s.oauth2.is_some()
            || s.login.is_some()
            || s.jwt.is_some()
            || s.basic.is_some()
            || s.sign.is_some())
    {
        return Err(format!(
            "{at}.aws: a request signed for AWS is signed in no other way (oauth2, login, jwt, basic, sign)"
        ));
    }
    let mut fields = Vec::new();
    // A sign-in at the vendor declares no fields - its token is OpenDuct's to keep, its client the two fields added
    // below - unless the vendor is a service of one's own, whose addresses the credential names (its instance).
    if s.oauth2.as_ref().is_some_and(|o| {
        matches!(o.grant.as_deref(), None | Some("authorization_code"))
            && !is_worked_out(&o.token)
            && !o.authorize.as_deref().is_some_and(is_worked_out)
    }) && !s.fields.is_empty()
    {
        return Err(format!(
            "{at}.fields: a sign-in where a person signs in at the vendor has no fields: its token is OpenDuct's to \
             keep (unless its authorize and token addresses name them: a service of one's own)"
        ));
    }
    for f in s.fields {
        if !named(&f.name) {
            return Err(format!(
                "{at}.fields: {:?} is lowercase letters, digits and '_'",
                f.name
            ));
        }
        fields.push(Field {
            name: f.name,
            label: f.label,
            secret: f.secret,
            optional: f.optional,
        });
    }
    if let Some(u) = &s.url_field
        && !fields.iter().any(|f| &f.name == u)
    {
        return Err(format!("{at}.url_field: there is no field {u}"));
    }
    // A person's sign-in at the vendor goes through the person's own app there: its client id and secret are the
    // credential's, asked before Connect, as any other credential's are - never the installation's.
    let at_vendor = s.login.is_none()
        && s.oauth2
            .as_ref()
            .is_some_and(|o| matches!(o.grant.as_deref(), None | Some("authorization_code")));
    let has = |fields: &[Field], name: &str| fields.iter().any(|f| f.name == name);
    if at_vendor && !has(&fields, "client_id") && !has(&fields, "client_secret") {
        fields.push(Field {
            name: "client_id".to_owned(),
            label: "Client ID".to_owned(),
            secret: false,
            optional: false,
        });
        fields.push(Field {
            name: "client_secret".to_owned(),
            label: "Client secret".to_owned(),
            secret: true,
            optional: false,
        });
    }
    let mut asked: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
    // A token the sign-in signs itself: read by its own text as `credential.jwt`, so no field may take that name.
    let jwt = s
        .jwt
        .map(|j| super::jwt::read(j, &format!("{at}.jwt"), format))
        .transpose()?;
    if jwt.is_some() && asked.iter().any(|a| a == "jwt") {
        return Err(format!(
            "{at}.fields: jwt is the token the sign-in makes: name the field another way"
        ));
    }
    let bearer = s
        .oauth2
        .as_ref()
        .is_some_and(|o| o.grant.as_deref() == Some("jwt_bearer"));
    if bearer && jwt.is_none() {
        return Err(format!(
            "{at}.jwt: the token a jwt_bearer sign-in signs and trades for an access token"
        ));
    }
    let oauth2 = s.oauth2.map(|o| oauth2(o, at, format, &fields)).transpose()?;
    // A token asked of the app with what the credential holds: kept and renewed as an OAuth token is.
    let oauth2 = match (oauth2, s.login) {
        (_, Some(login)) => Some(OAuth2 {
            grant: Grant::Login,
            authorize: String::new(),
            token: String::new(),
            token_named: None,
            authorize_named: None,
            hosts: Vec::new(),
            own: None,
            own_client: false,
            scopes: Vec::new(),
            extra: Vec::new(),
            client_basic: false,
            client_id_name: "client_id".to_owned(),
            callback_fields: Vec::new(),
            after_connect: None,
            keep: Vec::new(),
            registration_fields: Vec::new(),
            json_body: false,
            redirect_uri: None,
            login: Some(super::login::read(login, &format!("{at}.login"), format)?),
        }),
        (other, None) => other,
    };
    // What the vendor's callback, and a request once connected, give are kept beside the token.
    if let Some(o) = &oauth2 {
        let extra = o
            .callback_fields
            .iter()
            .map(|(k, _)| k.clone())
            .chain(
                o.after_connect
                    .iter()
                    .flat_map(|(_, keep)| keep.iter().map(|(k, _)| k.clone())),
            )
            .chain(o.keep.iter().map(|(k, _)| k.clone()))
            .chain(o.login.iter().flat_map(|l| l.keep.iter().map(|(k, _)| k.clone())));
        for name in extra.collect::<Vec<_>>() {
            if !named(&name) || TOKEN_FIELDS.contains(&name.as_str()) {
                return Err(format!(
                    "{at}.oauth2: {name:?} is a field's name (lowercase letters, digits and '_'), and not the token's own"
                ));
            }
            if !fields.iter().any(|f| f.name == name) {
                fields.push(Field {
                    label: name.replace('_', " "),
                    name,
                    secret: false,
                    optional: true,
                });
            }
        }
    }
    // What a vendor wants beside the client (a developer token) is the credential's too, asked with the client. A
    // credential connected before its client was its own still reads it from the installation's earlier registration.
    if let Some(o) = &oauth2 {
        for f in &o.registration_fields {
            asked.push(f.name.clone());
            fields.push(f.clone());
        }
    }
    // A token the vendor gives is kept in fields of OpenDuct's own: secret, and never asked of a person.
    if oauth2.is_some() {
        for name in TOKEN_FIELDS {
            if !fields.iter().any(|f| f.name == *name) {
                fields.push(Field {
                    name: (*name).to_owned(),
                    label: (*name).replace('_', " "),
                    secret: *name != "expires_at",
                    optional: true,
                });
            }
        }
    }
    let signed = SignIn {
        id: s.id,
        label: s.label,
        fields,
        asked,
        headers: templates(&s.headers, &format!("{at}.headers"), format)?,
        query: templates(&s.query, &format!("{at}.query"), format)?,
        body: templates(&s.body, &format!("{at}.body"), format)?,
        sign: s
            .sign
            .map(|f| super::request_sign::read(f, &format!("{at}.sign"), format))
            .transpose()?,
        aws: s
            .aws
            .map(|f| super::aws_sign::read(f, &format!("{at}.aws"), format))
            .transpose()?,
        basic: s
            .basic
            .map(|b| {
                Ok::<_, String>((
                    template(&b.username, &format!("{at}.basic.username"), format)?,
                    template(&b.password, &format!("{at}.basic.password"), format)?,
                ))
            })
            .transpose()?,
        url_field: s.url_field,
        base: s
            .base_url
            .as_deref()
            .map(|b| template(b.trim_end_matches('/'), &format!("{at}.base_url"), format))
            .transpose()?,
        base_source: s.base_url,
        oauth2,
        jwt,
    };
    super::reads::templates(&signed.headers, &format!("{at}.headers"), super::reads::SIGN_IN)?;
    super::reads::templates(&signed.query, &format!("{at}.query"), super::reads::SIGN_IN)?;
    super::reads::templates(&signed.body, &format!("{at}.body"), super::reads::SIGN_IN)?;
    if let Some((user, password)) = &signed.basic {
        super::reads::template(user, &format!("{at}.basic.username"), super::reads::SIGN_IN)?;
        super::reads::template(password, &format!("{at}.basic.password"), super::reads::SIGN_IN)?;
    }
    Ok(signed)
}

/// A sign-in's `oauth2:` entry, read and checked against the sign-in's own `fields`.
fn oauth2(o: OAuth2File, at: &str, format: Format, fields: &[Field]) -> Result<OAuth2, String> {
    let grant = match o.grant.as_deref() {
        None | Some("authorization_code") => Grant::AuthorizationCode,
        Some("client_credentials") => Grant::ClientCredentials,
        Some("jwt_bearer") => Grant::JwtBearer,
        Some(other) => {
            return Err(format!(
                "{at}.oauth2.grant: authorization_code or client_credentials, not {other:?}"
            ));
        }
    };
    // What the vendor is given as redirect_uri in place of OpenDuct's callback address: eBay's RuName, the name of
    // the callback the developer registered with eBay, held by the install's registration (or the credential).
    let redirect_uri = match o.redirect_uri.as_deref() {
        None => None,
        Some(_) if grant != Grant::AuthorizationCode => {
            return Err(format!(
                "{at}.oauth2.redirect_uri: only a person's sign-in at the vendor is sent back to an address"
            ));
        }
        Some(r) => {
            let t = template(r, &format!("{at}.oauth2.redirect_uri"), format)?;
            super::reads::template(&t, &format!("{at}.oauth2.redirect_uri"), super::reads::SIGN_IN)?;
            Some(t)
        }
    };
    let authorize = match (grant, o.authorize) {
        (Grant::AuthorizationCode, Some(a)) => a,
        (Grant::AuthorizationCode, None) => {
            return Err(format!(
                "{at}.oauth2.authorize: where a person signs in at the vendor"
            ));
        }
        (Grant::ClientCredentials | Grant::JwtBearer | Grant::Login, _) => String::new(),
    };
    // An address naming the credential's fields (a store's, an instance's, a server of one's own) is filled
    // in as it is used, and is then one of the app's hosts or the address the credential itself gives: a
    // field cannot send the client's secret, or the person, elsewhere.
    let address_named = |url: &str, name: &str| -> Result<Option<crate::template::Template>, String> {
        if !is_worked_out(url) {
            return Ok(None);
        }
        if !(url.starts_with("https://") || url.starts_with("{{")) {
            return Err(format!(
                "{at}.oauth2.{name}: an https:// address, or one that begins with a credential's field"
            ));
        }
        let t = template(url, &format!("{at}.oauth2.{name}"), format)?;
        super::reads::template(&t, &format!("{at}.oauth2.{name}"), super::reads::SIGN_IN)?;
        Ok(Some(t))
    };
    let token_named = address_named(&o.token, "token")?;
    let authorize_named = address_named(&authorize, "authorize")?;
    // Every field an address names is one the sign-in asks for (the client's two are always there).
    for url in [&o.token, &authorize] {
        let mut rest = url.as_str();
        while let Some(i) = rest.find("credential.") {
            rest = &rest[i + "credential.".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !fields.iter().any(|f| f.name == name) {
                return Err(format!(
                    "{at}.oauth2: its addresses name the credential's field {name}, and the sign-in has none (fields:)"
                ));
            }
        }
    }
    // A person's sign-in at the vendor is through the client of the person's own app there, which the
    // credential holds: both its id and its secret.
    let has = |name: &str| fields.iter().any(|f: &Field| f.name == name);
    let own_client = grant == Grant::AuthorizationCode && has("client_id") && has("client_secret");
    if grant == Grant::AuthorizationCode && has("client_id") != has("client_secret") {
        return Err(format!(
            "{at}.fields: a client of the credential's own has both a client_id and a client_secret field"
        ));
    }
    for (name, url, named) in [
        ("authorize", &authorize, authorize_named.is_some()),
        ("token", &o.token, token_named.is_some()),
    ] {
        if url.is_empty() || named {
            continue;
        }
        let parsed = reqwest::Url::parse(url).map_err(|e| format!("{at}.oauth2.{name}: {e}"))?;
        if !secure_address(&parsed) {
            return Err(format!("{at}.oauth2.{name}: is an https:// address"));
        }
    }
    if grant == Grant::ClientCredentials {
        for needed in ["client_id", "client_secret"] {
            if !fields.iter().any(|f: &Field| f.name == needed) {
                return Err(format!(
                    "{at}.fields: a client_credentials sign-in has a {needed} field"
                ));
            }
        }
    }
    let client_basic = match o.client_auth.as_deref() {
        None | Some("body") => false,
        Some("basic") => true,
        Some(other) => return Err(format!("{at}.oauth2.client_auth: body or basic, not {other:?}")),
    };
    // The client's id under the vendor's own name, where OAuth 2.0's is not the one it takes (TikTok's client_key).
    let client_id_name = match o.client_id_name {
        None => "client_id".to_owned(),
        Some(n) if named(&n) && grant == Grant::AuthorizationCode && !client_basic => n,
        Some(n) => {
            return Err(format!(
                "{at}.oauth2.client_id_name: {n:?} is a name (lowercase letters, digits and '_'), for a sign-in where a \
                 person signs in at the vendor and the client goes in the form"
            ));
        }
    };
    let after_connect = match o.after_connect {
        Some(a) => {
            let parsed =
                reqwest::Url::parse(&a.url).map_err(|e| format!("{at}.oauth2.after_connect.url: {e}"))?;
            if !secure_address(&parsed) {
                return Err(format!("{at}.oauth2.after_connect.url: is an https:// address"));
            }
            let keep = a
                .keep
                .iter()
                .map(|(k, e)| {
                    expression(Some(e), &format!("{at}.oauth2.after_connect.keep.{k}"))
                        .map(|c| (k.clone(), c))
                })
                .collect::<Result<Vec<_>, String>>()?
                .into_iter()
                .filter_map(|(k, c)| c.map(|c| (k, c)))
                .collect();
            Some((a.url, keep))
        }
        None => None,
    };
    // What the install's registration holds beside the client: for a sign-in through that registration.
    if o.registration.len() > 5 {
        return Err(format!("{at}.oauth2.registration: at most 5 fields"));
    }
    let mut registration_fields = Vec::new();
    for f in o.registration {
        let taken = matches!(f.name.as_str(), "client_id" | "client_secret")
            || TOKEN_FIELDS.contains(&f.name.as_str())
            || fields.iter().any(|x: &Field| x.name == f.name);
        if !named(&f.name) || taken || grant != Grant::AuthorizationCode {
            return Err(format!(
                "{at}.oauth2.registration: {:?} is a new field's name (lowercase letters, digits and '_'), \
                 of a sign-in where a person signs in at the vendor",
                f.name
            ));
        }
        registration_fields.push(Field {
            name: f.name,
            label: f.label,
            secret: f.secret,
            optional: true,
        });
    }
    if o.keep.len() > 10 {
        return Err(format!("{at}.oauth2.keep: at most 10 fields"));
    }
    let keep = o
        .keep
        .iter()
        .map(|(k, e)| {
            let here = format!("{at}.oauth2.keep.{k}");
            let read = expression(Some(e), &here)?.ok_or_else(|| here.clone())?;
            if read.names().iter().any(|n| n == "credential") {
                return Err(format!(
                    "{here}: reads credential, which means nothing here: it reads the token answer (value)"
                ));
            }
            Ok((k.clone(), read))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(OAuth2 {
        grant,
        authorize,
        token: o.token,
        token_named,
        authorize_named,
        hosts: Vec::new(),
        own: None,
        own_client,
        scopes: o.scopes,
        extra: o.extra.into_iter().collect(),
        client_basic,
        client_id_name,
        callback_fields: o.callback_fields.into_iter().collect(),
        after_connect,
        keep,
        registration_fields,
        json_body: match o.token_body.as_deref() {
            None | Some("form") => false,
            Some("json") => true,
            Some(other) => {
                return Err(format!("{at}.oauth2.token_body: form or json, not {other:?}"));
            }
        },
        redirect_uri,
        login: None,
    })
}
