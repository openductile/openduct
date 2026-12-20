// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The studio's API: signing in, and who may do what where. The first visit makes the installation's admin and a
//! first workspace; after that every request names the workspace it is for (`x-openduct-workspace`, or the user's
//! first) and passes if the user's role there allows it - a viewer looks, an editor builds and runs, an admin also
//! manages the workspace's members. The installation's admin is an admin of every workspace.

use hyper::header::{self, HeaderValue};
use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use crate::State;
use crate::auth::{MAX_PASSWORD, MIN_PASSWORD, SESSION, hash_password, password_ok};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Member, Role, SCHEMA, User, Workspace, member_key, new_id, now};
use crate::two_factor::{BY_PASSWORD, BY_SSO};

/// The session cookie's name.
pub(crate) const COOKIE: &str = "openduct_session";

/// A hash no password matches, checked when an account does not exist, so a wrong address takes as long to refuse
/// as a wrong password and cannot be told from it.
const NO_ACCOUNT: &str =
    "pbkdf2-sha256$600000$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

/// Every request of the studio's API: handled, and - when it changes something - written to the audit log, with who
/// asked read before it is handled (audit.rs).
pub(crate) async fn route(state: &State, call: Call) -> Answer {
    let asked = crate::audit::before(state, &call).await; // audit log
    let frame = crate::embed::frame_for(state, &call).await; // embedding: a page its site may frame
    let mut answer = routed(state, call).await;
    if let Some(site) = frame {
        crate::embed::allow_frame(&mut answer, &site);
    }
    if let Some(asked) = asked {
        crate::audit::after(state, asked, answer.status()).await;
    }
    answer
}

async fn routed(state: &State, call: Call) -> Answer {
    match (&call.method, call.path.as_str()) {
        (&Method::GET, "/health") => json(StatusCode::OK, &json!({ "status": "ok" })),
        // Signing in through an identity provider.
        _ if let Some(answer) = crate::sign_in::route(state, &call).await => answer,
        (&Method::GET, "/api/status") => status(state).await,
        (&Method::POST, "/api/setup") => setup(state, &call).await,
        (&Method::POST, "/api/sign-in") => sign_in(state, &call).await,
        (&Method::POST, "/api/sign-out") => sign_out(state, &call).await,
        (&Method::POST, "/api/password") => password(state, &call).await,
        _ if let Some(answer) = crate::two_factor::route(state, &call).await => answer, // two-factor sign-in
        _ if let Some(answer) = crate::roles::route(state, &call).await => answer,      // custom roles
        _ if let Some(answer) = crate::log_streams::route(state, &call).await => answer, // log streaming
        _ if let Some(answer) = crate::policies::route(state, &call).await => answer,   // policies
        _ if let Some(answer) = crate::security_report::route(state, &call).await => answer, // security report
        (&Method::GET, "/api/templates") => crate::templates::list(state, &call).await,
        (&Method::GET, "/api/apps") => crate::app_catalog::list(state, &call).await,
        (&Method::GET, "/api/runs") => crate::history::all_runs(state, &call).await,
        (&Method::GET, "/api/logs") => crate::logs::list(state, &call).await,
        (&Method::GET, "/api/audit") => crate::audit::list(state, &call).await, // audit log
        _ if let Some(answer) = crate::computer::route(state, &call).await => answer, // computer use
        (&Method::GET, "/api/dashboard") => crate::dashboard::dashboard(state, &call).await,
        (&Method::GET, "/api/overview") => crate::dashboard::overview(state, &call).await,
        (&Method::GET, "/api/session") => match signed_in(state, &call).await {
            Ok((user, cookie)) => {
                let mut body = session_body(state, &user, &cookie).await;
                crate::embed::narrow(state, &call, &mut body).await; // embedding: a frame's one workspace
                json(StatusCode::OK, &body)
            }
            Err(answer) => answer,
        },
        _ if let Some(answer) = crate::keeping::route(state, &call).await => answer, // Keep nothing
        _ if let Some(answer) = crate::costs::route(state, &call).await => answer,   // what runs cost
        _ if let Some(answer) = crate::installation::route(state, &call).await => answer, // installation
        _ if let Some(answer) = crate::workspaces::route(state, &call).await => answer,
        _ if let Some(answer) = crate::cicd::route(state, &call).await => answer, // developer CI/CD
        _ if let Some(answer) = crate::testing::api::route(state, &call).await => answer, // testing safely
        _ if let Some(answer) = crate::api_tokens::route(state, &call).await => answer, // developer CI/CD
        _ if let Some(answer) = crate::public_api::route(state, &call).await => answer, // public API description
        _ if let Some(answer) = crate::embed::route(state, &call).await => answer,      // embedding
        _ if let Some(answer) = crate::organise::api::route(state, &call).await => answer, // folders and tags
        _ if let Some(answer) = crate::versions::route(state, &call).await => answer,   // named versions
        _ if let Some(answer) = crate::uses::route(state, &call).await => answer,       // what uses what
        _ if let Some(answer) = crate::chat::a2a::route(state, &call).await => answer,  // served over A2A
        _ if let Some(answer) = crate::workflows::route(state, &call).await => answer,
        _ if let Some(answer) = crate::credentials::route(state, &call).await => answer,
        _ if let Some(answer) = crate::step_text::route(state, &call).await => answer, // a step as text
        _ if let Some(answer) = crate::intake_play::route(state, &call).await => answer, // an intake played
        _ if let Some(answer) = crate::credential_sharing::route(state, &call).await => answer, // credential sharing
        _ if let Some(answer) = crate::variables::route(state, &call).await => answer,
        _ if let Some(answer) = crate::sends::route(state, &call).await => answer, // e-mail sent once, suppressed
        _ if let Some(answer) = crate::oauth::route(state, &call).await => answer,
        _ if let Some(answer) = crate::files::route(state, &call).await => answer,
        _ if let Some(answer) = crate::run_files::route(state, &call).await => answer, // files
        _ if let Some(answer) = crate::file_links::api::route(state, &call).await => answer, // file links
        _ if let Some(answer) = crate::pipelines::route(state, &call).await => answer,
        _ if let Some(answer) = crate::mcp::route(state, &call).await => answer, // MCP
        _ if let Some(answer) = crate::devices::route(state, &call).await => answer, // devices
        _ if let Some(answer) = crate::custom_apps::route(state, &call).await => answer, // app generator
        // forms-and-resume
        _ if let Some(answer) = crate::forms::route(state, &call).await => answer,
        _ if let Some(answer) = crate::tables::api::route(state, &call).await => answer, // data tables
        // browser
        (&Method::GET, "/api/browser") => crate::browser::set_up(state, &call).await,
        (&Method::GET, "/api/storage/roots") => crate::storage::roots(state, &call).await, // storage
        // approvals
        _ if let Some(answer) = crate::approvals::route(state, &call).await => answer,
        // command and SSH
        (&Method::GET, "/api/commands") => crate::commands::allowed(state, &call).await,
        // steps on this machine's Python and Node.js
        _ if let Some(answer) = crate::packages::route(state, &call).await => answer,
        (_, path) if path.starts_with("/api/") || path.starts_with("/hooks/") => {
            problem(StatusCode::NOT_FOUND, "no such request")
        }
        (&Method::GET | &Method::HEAD, path) => crate::assets::serve(path),
        _ => problem(StatusCode::METHOD_NOT_ALLOWED, "not a request the studio takes"),
    }
}

async fn status(state: &State) -> Answer {
    if let Err(e) = state.model.users.refresh().await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    // A studio set up as it starts, or taking no passwords, is never set up by a visit.
    let setup = state.install.first_visit_sets_up() && state.model.users.is_empty().await;
    json(
        StatusCode::OK,
        &json!({
            "setup": setup,
            // Whether the first account needs the setup token: said only while there is none.
            "setup_token": setup && state.setup_token.is_some(),
            "version": env!("CARGO_PKG_VERSION"),
            "keeping": crate::keeping::shown(), // Keep nothing
            "password_sign_in": state.install.passwords(),
            // Signing in through an identity provider: each provider's id, name and kind, for the sign-in page.
            "providers": crate::sign_in::listed(state),
        }),
    )
}

pub(crate) fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// What is wrong with the details of a new account, if anything.
pub(crate) fn account_problem(email: &str, name: &str, password: &str) -> Option<String> {
    if let Some(why) = details_problem(email, name) {
        return Some(why);
    }
    let length = password.chars().count();
    if !(MIN_PASSWORD..=MAX_PASSWORD).contains(&length) {
        return Some(format!(
            "a password of {MIN_PASSWORD} to {MAX_PASSWORD} characters"
        ));
    }
    None
}

/// What is wrong with a new account's address and name, if anything.
pub(crate) fn details_problem(email: &str, name: &str) -> Option<String> {
    let at = email.find('@');
    if email.len() > 254
        || at.is_none_or(|i| i == 0 || i + 1 >= email.len())
        || email.contains(char::is_whitespace)
    {
        return Some("an e-mail address, as name@example.com".to_owned());
    }
    if name.trim().is_empty() || name.chars().count() > 100 {
        return Some("a name, of at most 100 characters".to_owned());
    }
    None
}

/// A new user, its password hashed off the request's thread.
pub(crate) async fn new_user(email: &str, name: &str, password: &str, admin: bool) -> Result<User, String> {
    let password = password.to_owned();
    let hashed = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|_| "cannot keep the password".to_owned())??;
    Ok(User {
        schema: SCHEMA,
        id: new_id(),
        email: email.to_owned(),
        name: name.to_owned(),
        password: hashed,
        generation: 1,
        admin,
        created: now(),
        updated: now(),
        deleted: None,
        links: Vec::new(),
        two_factor: None,
        two_factor_pending: None,
    })
}

/// What a first visit without the setup token is told.
const SETUP_TOKEN_NEEDED: &str = "this studio can be reached from other machines, so its first account needs the \
    setup token: OpenDuct wrote it to its output when it started (the line that begins \"Setup token:\"), unless it \
    was given one with --studio-setup-token-file";

async fn setup(state: &State, call: &Call) -> Answer {
    if !state.install.first_visit_sets_up() {
        return problem(StatusCode::FORBIDDEN, crate::install::SET_UP_ALREADY); // unattended setup
    }
    // One at a time, so two first visits cannot both make an admin.
    let _one = state.setup.lock().await;
    if let Err(e) = state.model.users.refresh().await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    if !state.model.users.is_empty().await {
        return problem(StatusCode::CONFLICT, "the studio is set up already: sign in");
    }
    // A studio other machines reach: its first account is made with the token only whoever started it can read.
    if let Some(token) = &state.setup_token {
        if !state.failures.may_try(call.peer) {
            return problem(
                StatusCode::TOO_MANY_REQUESTS,
                "too many wrong setup tokens: wait a minute",
            );
        }
        if !crate::setup_token::is(token, text(&call.body, "setup_token")) {
            state.failures.failed(call.peer);
            tracing::warn!(peer = %call.peer, "the first account was asked for without the setup token");
            return problem(StatusCode::FORBIDDEN, SETUP_TOKEN_NEEDED);
        }
    }
    let email = text(&call.body, "email").trim().to_ascii_lowercase();
    let name = text(&call.body, "name").trim().to_owned();
    let password = text(&call.body, "password").to_owned();
    if let Some(why) = account_problem(&email, &name, &password) {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, &why);
    }
    let user = match new_user(&email, &name, &password, true).await {
        Ok(u) => u,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let workspace = Workspace {
        schema: SCHEMA,
        id: new_id(),
        name: "My workspace".to_owned(),
        created: now(),
        updated: now(),
        deleted: None,
        alerts: Vec::new(),
        two_factor_required: false,
    };
    let member = Member {
        schema: SCHEMA,
        workspace: workspace.id.clone(),
        user: user.id.clone(),
        role: Role::Admin,
        added: now(),
        by: user.id.clone(),
        deleted: None,
        custom_role: None,
    };
    let kept = async {
        state.model.workspaces.put(&workspace.id, &workspace).await?;
        state
            .model
            .members
            .put(&member_key(&workspace.id, &user.id), &member)
            .await?;
        state.model.users.put(&email, &user).await
    };
    if let Err(e) = kept.await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    tracing::info!(
        email,
        "studio set up: the admin's account and a first workspace made"
    );
    with_session(state, StatusCode::CREATED, &user, BY_PASSWORD).await
}

async fn sign_in(state: &State, call: &Call) -> Answer {
    if !state.install.passwords() {
        return problem(StatusCode::FORBIDDEN, crate::install::NO_PASSWORDS); // unattended setup
    }
    if !state.failures.may_try(call.peer) {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            "too many failed sign-ins: wait a minute",
        );
    }
    let email = text(&call.body, "email").trim().to_ascii_lowercase();
    let password = text(&call.body, "password").to_owned();
    if password.chars().count() > MAX_PASSWORD {
        return problem(
            StatusCode::UNAUTHORIZED,
            "the e-mail address or the password is wrong",
        );
    }
    let _ = state.model.users.refresh().await;
    let user = state
        .model
        .users
        .get(&email)
        .await
        .filter(|u| u.deleted.is_none());
    // An account without a password takes as long to refuse as one with.
    let stored = user
        .as_ref()
        .map(|u| u.password.as_str())
        .filter(|p| !p.is_empty())
        .unwrap_or(NO_ACCOUNT)
        .to_owned();
    let matches = tokio::task::spawn_blocking(move || password_ok(&stored, &password))
        .await
        .unwrap_or(false);
    match user {
        // two-factor sign-in: the password was right; a code is still to come, with this ticket.
        Some(user) if matches && user.two_factor.is_some() => json(
            StatusCode::ACCEPTED,
            &json!({
                "two_factor": true,
                "ticket": crate::two_factor::ticket(state, &user.email, user.generation, None),
            }),
        ),
        Some(user) if matches => {
            state.failures.succeeded(call.peer);
            with_session(state, StatusCode::OK, &user, BY_PASSWORD).await
        }
        _ => {
            state.failures.failed(call.peer);
            problem(
                StatusCode::UNAUTHORIZED,
                "the e-mail address or the password is wrong",
            )
        }
    }
}

async fn sign_out(state: &State, call: &Call) -> Answer {
    let (mut user, _) = match changing(state, call).await {
        Ok(signed) => signed,
        Err(answer) => return answer,
    };
    // Every session of the user ends: a new generation makes the old cookies worthless.
    user.generation += 1;
    user.updated = now();
    if let Err(e) = state.model.users.put(&user.email.clone(), &user).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    // Signed in through an identity provider that signs people out too: where the page sends them next.
    let elsewhere = crate::sign_in::sign_out_at(state, &user).await;
    let mut answer = json(
        StatusCode::OK,
        &json!({ "signed_out": true, "sign_out_at": elsewhere }),
    );
    set_cookie(state, &mut answer, "", 0);
    answer
}

/// A new password for the signed-in user, given the present one; every other session ends.
async fn password(state: &State, call: &Call) -> Answer {
    if !state.install.passwords() {
        return problem(StatusCode::FORBIDDEN, crate::install::NO_PASSWORDS); // unattended setup
    }
    let (mut user, cookie) = match changing(state, call).await {
        Ok(signed) => signed,
        Err(answer) => return answer,
    };
    let (present, new) = (
        text(&call.body, "password").to_owned(),
        text(&call.body, "new_password").to_owned(),
    );
    let stored = user.password.clone();
    let checks = tokio::task::spawn_blocking(move || password_ok(&stored, &present))
        .await
        .unwrap_or(false);
    if !checks {
        state.failures.failed(call.peer);
        return problem(StatusCode::UNAUTHORIZED, "the present password is wrong");
    }
    if let Some(why) = account_problem(&user.email, &user.name, &new) {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, &why);
    }
    match tokio::task::spawn_blocking(move || hash_password(&new)).await {
        Ok(Ok(h)) => user.password = h,
        _ => return problem(StatusCode::INTERNAL_SERVER_ERROR, "cannot keep the password"),
    }
    user.generation += 1;
    user.updated = now();
    if let Err(e) = state.model.users.put(&user.email.clone(), &user).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let how = how_of(state, &cookie); // as this session was signed in
    with_session(state, StatusCode::OK, &user, &how).await
}

/// The signed-in user, and the session's cookie value; a 401 answer if there is none.
pub(crate) async fn signed_in(state: &State, call: &Call) -> Result<(User, String), Answer> {
    // unattended setup: the admin token acts as the installation's admin, with no session.
    if let Some(by_token) = crate::install::admin_by_token(state, call).await {
        return by_token.map(|user| (user, String::new()));
    }
    let refused = || problem(StatusCode::UNAUTHORIZED, "sign in first");
    let Some(cookie) = call.cookie.clone() else {
        // embedding: a framed session, for what only reads.
        return crate::embed::signed_in(state, call).await.ok_or_else(refused);
    };
    let (email, generation, bound) = state.keys.check_bound(&cookie).ok_or_else(refused)?;
    // Signing in through a proxy: a session made for the identity a proxy passed on is good only on a request that
    // carries that same identity - never on one without it, or with another's (sign_in/proxy).
    if bound.is_some() && bound != call.proxy {
        return Err(refused());
    }
    let user = state.model.users.get(&email).await.ok_or_else(refused)?;
    if user.generation != generation || user.deleted.is_some() {
        return Err(refused());
    }
    Ok((user, cookie))
}

/// How a session was signed in (`password`, `code`, `sso`); empty for none (the admin token).
pub(crate) fn how_of(state: &State, cookie: &str) -> String {
    state.keys.read(cookie).map_or_else(String::new, |s| s.how)
}

/// As [`signed_in`], for a change: the session's token must come with it.
pub(crate) async fn changing(state: &State, call: &Call) -> Result<(User, String), Answer> {
    // unattended setup: a token is not sent by a browser on its own, so it needs no session's token beside it.
    if let Some(by_token) = crate::install::admin_by_token(state, call).await {
        return by_token.map(|user| (user, String::new()));
    }
    let (user, cookie) = signed_in(state, call).await?;
    match &call.csrf {
        Some(token) if state.keys.csrf_ok(&cookie, token) => Ok((user, cookie)),
        _ => Err(problem(
            StatusCode::FORBIDDEN,
            "a change without the session's token",
        )),
    }
}

/// Who asks, in which workspace, with which role.
#[derive(Debug, Clone)]
pub(crate) struct Access {
    pub user: User,
    pub workspace: Workspace,
    /// The built-in role, or the one a custom role amounts to.
    pub role: Role,
    /// The permissions of a custom role, when the person holds one (roles.rs).
    pub custom: Option<Vec<crate::roles::Permission>>,
}

impl Access {
    /// Whether the person may do `p` here.
    pub(crate) fn may(&self, p: crate::roles::Permission) -> bool {
        crate::roles::permissions_of(self.role, self.custom.as_deref()).contains(&p)
    }
}

/// The signed-in user in the workspace the request names, if its role there is at least `need`; a change must carry
/// the session's token.
pub(crate) async fn access(state: &State, call: &Call, need: Role) -> Result<Access, Answer> {
    // developer CI/CD: a request signed with an API token instead of a session (the admin token is the admin's).
    if !crate::install::carries_admin_token(state, call)
        && let Some(by_token) = crate::api_tokens::access(state, call, need).await
    {
        return by_token;
    }
    // embedding: a request of a framed session.
    if let Some(framed) = crate::embed::access(state, call, need).await {
        return framed;
    }
    let change = call.method != Method::GET && call.method != Method::HEAD;
    let (user, cookie) = if change {
        changing(state, call).await?
    } else {
        signed_in(state, call).await?
    };
    let mine = state.model.workspaces_of(&user).await;
    let found = match &call.workspace {
        Some(id) => mine.into_iter().find(|(w, _)| &w.id == id),
        None => mine.into_iter().next(),
    };
    let Some((workspace, role)) = found else {
        return Err(problem(StatusCode::NOT_FOUND, "no such workspace"));
    };
    // two-factor sign-in: a workspace that requires it is open only to a session signed in with it.
    crate::two_factor::open_to(state, &cookie, &workspace)?;
    // custom roles: what the request takes is in the role's permissions.
    let custom = crate::roles::custom_permissions(state, &user, &workspace.id).await;
    let role = custom.as_deref().map_or(role, crate::roles::level);
    if let Some(permissions) = &custom {
        if !crate::roles::allows(permissions, &call.method, &call.path, need) {
            return Err(problem(
                StatusCode::FORBIDDEN,
                "your role in the workspace does not allow this",
            ));
        }
    } else if role < need {
        let what = match need {
            Role::Admin => "an admin's",
            Role::Editor => "an editor's",
            Role::Viewer => "a viewer's",
        };
        return Err(problem(
            StatusCode::FORBIDDEN,
            &format!("this needs {what} role in the workspace"),
        ));
    }
    Ok(Access {
        user,
        workspace,
        role,
        custom,
    })
}

async fn session_body(state: &State, user: &User, cookie: &str) -> Value {
    let mut workspaces: Vec<Value> = Vec::new();
    for (w, role) in state.model.workspaces_of(user).await {
        // custom roles: what the person may do there, for the page to offer only that.
        let custom = crate::roles::custom_permissions(state, user, &w.id).await;
        let role = custom.as_deref().map_or(role, crate::roles::level);
        let permissions = crate::roles::permissions_of(role, custom.as_deref());
        workspaces.push(json!({
            "id": w.id, "name": w.name, "role": role, "two_factor_required": w.two_factor_required,
            "permissions": permissions, "custom_role": custom.is_some(),
        }));
    }
    json!({
        "account": {
            "id": user.id, "email": user.email, "name": user.name, "admin": user.admin,
            // two-factor sign-in
            "two_factor": user.two_factor.is_some(),
            "recovery_codes_left": user.two_factor.as_ref().map(|t| t.recovery.len()),
            "signed_in_with": how_of(state, cookie),
            "password": !user.password.is_empty(),
            // A directory's (LDAP) account: its user name and password there confirm a change to its sign-in.
            "directory": user.password.is_empty() && crate::sign_in::directory_session(state, user).is_some(),
        },
        "workspaces": workspaces,
        "csrf": state.keys.csrf(cookie),
        "keeping": crate::keeping::shown(), // Keep nothing
    })
}

/// A new session for `user`, signed in `how` (`password`, `code`: two_factor.rs), as the answer.
pub(crate) async fn with_session(state: &State, status: StatusCode, user: &User, how: &str) -> Answer {
    with_session_and(state, status, user, (SESSION, how), Value::Null).await
}

/// A new session for `user` lasting `lasts`, signed in `how` (a directory's sign-in, a code after it), as the
/// answer.
pub(crate) async fn with_session_for(
    state: &State,
    status: StatusCode,
    user: &User,
    lasts: std::time::Duration,
    how: &str,
) -> Answer {
    with_session_and(state, status, user, (lasts, how), Value::Null).await
}

/// A session for `user` lasting as long and signed in as `(lasts, how)` say, with `more` (an object) in the answer
/// beside it (new recovery codes, shown once).
pub(crate) async fn with_session_and(
    state: &State,
    status: StatusCode,
    user: &User,
    (lasts, how): (std::time::Duration, &str),
    more: Value,
) -> Answer {
    let cookie = state.keys.session_for(&user.email, user.generation, lasts, how);
    let mut body = session_body(state, user, &cookie).await;
    if let (Some(fields), Value::Object(more)) = (body.as_object_mut(), more) {
        fields.extend(more);
    }
    let mut answer = json(status, &body);
    set_cookie(state, &mut answer, &cookie, lasts.as_secs());
    answer
}

/// The `Set-Cookie` of a session for `user` through an identity provider, lasting `lasts`: for an answer that sends
/// the browser on.
pub(crate) fn session_cookie(state: &State, user: &User, lasts: std::time::Duration) -> String {
    let cookie = state
        .keys
        .session_for(&user.email, user.generation, lasts, BY_SSO);
    cookie_text(state, &cookie, lasts.as_secs())
}

/// A session for `user` lasting `lasts`, made for the proxy's identity `bound` (sign_in/proxy): its value, and the
/// `Set-Cookie` that gives it to the browser.
pub(crate) fn bound_session(
    state: &State,
    user: &User,
    lasts: std::time::Duration,
    bound: &str,
) -> (String, String) {
    let value = state
        .keys
        .session_bound(&user.email, user.generation, lasts, bound, BY_SSO);
    let text = cookie_text(state, &value, lasts.as_secs());
    (value, text)
}

/// The `Set-Cookie` that takes the session cookie away.
pub(crate) fn cleared_session(state: &State) -> String {
    cookie_text(state, "", 0)
}

fn cookie_text(state: &State, value: &str, max_age: u64) -> String {
    let secure = if state.secure_cookies { "; Secure" } else { "" };
    format!("{COOKIE}={value}; HttpOnly; SameSite=Strict; Path=/; Max-Age={max_age}{secure}")
}

fn set_cookie(state: &State, answer: &mut Answer, value: &str, max_age: u64) {
    if let Ok(v) = HeaderValue::from_str(&cookie_text(state, value, max_age)) {
        answer.headers_mut().insert(header::SET_COOKIE, v);
    }
}
