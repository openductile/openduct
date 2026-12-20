// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An installation set up without a first visit, for a studio that runs as part of a service of its own or on a
//! server open to the internet from its first minute.
//!
//! - **`--setup-admin <email>` and `--admin-token-file <file>`**: the installation's admin and a first workspace are
//!   made as it starts, when it has no accounts yet. The first visit then makes nothing (`POST /api/setup` is
//!   refused). The file's token acts as that admin on the studio's API (`Authorization: Bearer <token>`): every
//!   workspace, its members and tokens - all but signing out and changing a password, which are a person's. Where
//!   people sign in with a password, the admin's first password is the token itself, to be changed at once.
//! - **`--no-password-sign-in`**: no password is taken at all - signing in, the first visit's setup and changing a
//!   password are refused - and members are made without one. People come in another way: a frame a site of the
//!   installation's makes for them, or a token.
//!
//! The token is read once, at start, and held only as its SHA-256; a request carrying it is told from one carrying a
//! workspace's API token before any other check.

use std::path::{Path, PathBuf};

use hyper::StatusCode;
use ring::digest;
use serde_json::{Value, json};

use crate::State;
use crate::http::{Answer, Call, problem};
use crate::model::{Member, Model, Role, SCHEMA, User, Workspace, member_key, now};

/// The shortest and longest admin token.
const TOKEN_LENGTH: std::ops::RangeInclusive<usize> = 32..=crate::auth::MAX_PASSWORD;
/// What a refused first visit says.
pub(crate) const SET_UP_ALREADY: &str =
    "this studio is set up by whoever runs it, not on a first visit: sign in with the account you were given";
/// What a password refused says.
pub(crate) const NO_PASSWORDS: &str =
    "this studio takes no passwords: open it from the site it is part of, or call it with a token";

/// How the installation is set up and signed in to.
#[derive(Debug, Clone, Default)]
pub struct Install {
    /// The installation's admin, made at start when there are no accounts (`--setup-admin`).
    pub setup_admin: Option<String>,
    /// The file holding the token that acts as the admin on the API (`--admin-token-file`).
    pub admin_token_file: Option<PathBuf>,
    /// No password is taken (`--no-password-sign-in`).
    pub no_password_sign_in: bool,
    /// The file holding the key credentials are sealed with (`--studio-key-file`); `None`: keys of the data directory.
    pub key_file: Option<PathBuf>,
}

/// What the studio holds of it while it runs.
#[derive(Debug, Default)]
pub(crate) struct Held {
    /// The admin's address, when set up unattended.
    admin: Option<String>,
    /// The admin token's SHA-256.
    token: Option<digest::Digest>,
    /// Whether people sign in with a password.
    passwords: bool,
}

impl Held {
    /// Whether the first visit may make the installation's admin.
    pub(crate) fn first_visit_sets_up(&self) -> bool {
        self.admin.is_none() && self.passwords
    }

    /// Whether people sign in with a password.
    pub(crate) fn passwords(&self) -> bool {
        self.passwords
    }
}

/// The admin token in `file`: read once, trimmed, 32 to 256 visible characters.
pub(crate) fn read_token(file: &Path) -> Result<String, String> {
    let shown = file.display();
    let text = std::fs::read_to_string(file).map_err(|e| {
        format!(
            "--admin-token-file {shown}: cannot read it ({e}). It holds the admin's token, made beforehand (openssl \
             rand -hex 32 > {shown})"
        )
    })?;
    let token = text.trim();
    if !TOKEN_LENGTH.contains(&token.len()) || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(format!(
            "--admin-token-file {shown}: a token is {} to {} letters, digits and signs, with no spaces (openssl rand \
             -hex 32)",
            TOKEN_LENGTH.start(),
            TOKEN_LENGTH.end()
        ));
    }
    Ok(token.to_owned())
}

/// The installation as it starts: its admin and a first workspace made when it has no accounts yet. Made with the
/// same ids on every node, so nodes of a cluster starting together make one admin, not several.
pub(crate) async fn set_up(model: &Model, install: &Install, token: Option<&str>) -> Result<Held, String> {
    let passwords = !install.no_password_sign_in;
    let mut held = Held {
        admin: None,
        token: token.map(|t| digest::digest(&digest::SHA256, t.as_bytes())),
        passwords,
    };
    model.users.refresh().await?;
    let Some(asked) = install.setup_admin.as_deref() else {
        if !passwords && model.users.is_empty().await {
            tracing::warn!(
                "no one can sign in: the studio takes no passwords and has no accounts (give --setup-admin)"
            );
        }
        return Ok(held);
    };
    let email = asked.trim().to_ascii_lowercase();
    let name = email.split('@').next().unwrap_or_default().to_owned();
    if let Some(why) = crate::api::details_problem(&email, &name) {
        return Err(format!("--setup-admin {asked}: {why}"));
    }
    held.admin = Some(email.clone());
    match model.users.get(&email).await.filter(|u| u.deleted.is_none()) {
        Some(user) if user.admin => return Ok(held),
        Some(_) => {
            return Err(format!(
                "--setup-admin {email}: that account is here, and not the installation's admin: name the admin's \
                 address"
            ));
        }
        None => {}
    }
    let password = match (passwords, token) {
        // The first password is the token, to be changed at once.
        (true, Some(token)) => {
            let token = token.to_owned();
            tokio::task::spawn_blocking(move || crate::auth::hash_password(&token))
                .await
                .map_err(|_| "cannot keep the admin's first password".to_owned())??
        }
        _ => String::new(),
    };
    let user = User {
        schema: SCHEMA,
        id: fixed_id("admin", &email),
        email: email.clone(),
        name,
        password,
        generation: 1,
        admin: true,
        created: now(),
        updated: now(),
        deleted: None,
        links: Vec::new(),
        two_factor: None,
        two_factor_pending: None,
    };
    model.workspaces.refresh().await?;
    let none_yet = model
        .workspaces
        .all()
        .await
        .iter()
        .all(|(_, w)| w.deleted.is_some());
    if none_yet {
        let workspace = Workspace {
            schema: SCHEMA,
            id: fixed_id("workspace", &email),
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
        model.workspaces.put(&workspace.id, &workspace).await?;
        model
            .members
            .put(&member_key(&workspace.id, &user.id), &member)
            .await?;
    }
    model.users.put(&email, &user).await?;
    tracing::info!(
        email,
        "studio set up unattended: the admin's account made, the first visit makes none"
    );
    Ok(held)
}

/// An id the same on every node for the same admin: a UUID (version 8) from the SHA-256 of what it is for.
fn fixed_id(what: &str, email: &str) -> String {
    let d = digest::digest(
        &digest::SHA256,
        format!("openduct unattended setup|{what}|{email}").as_bytes(),
    );
    let mut bytes: Vec<u8> = d.as_ref().iter().take(16).copied().collect();
    if let Some(b) = bytes.get_mut(6) {
        *b = (*b & 0x0f) | 0x80;
    }
    if let Some(b) = bytes.get_mut(8) {
        *b = (*b & 0x3f) | 0x80;
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    [0..8, 8..12, 12..16, 16..20, 20..32]
        .into_iter()
        .map(|r| hex.get(r).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("-")
}

/// Whether a request carries the admin token.
pub(crate) fn carries_admin_token(state: &State, call: &Call) -> bool {
    let Some(held) = state.install.token.as_ref() else {
        return false;
    };
    bearer(call)
        .is_some_and(|given| digest::digest(&digest::SHA256, given.as_bytes()).as_ref() == held.as_ref())
}

fn bearer(call: &Call) -> Option<&str> {
    call.headers
        .iter()
        .find(|(k, _)| k == "authorization")
        .map(|(_, v)| v.trim())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(str::trim)
}

/// The admin a request with the admin token acts as; `None` when it carries none, a refusal for what only a person
/// does (signing out, changing a password).
pub(crate) async fn admin_by_token(state: &State, call: &Call) -> Option<Result<User, Answer>> {
    if !carries_admin_token(state, call) {
        return None;
    }
    if matches!(call.path.as_str(), "/api/sign-out" | "/api/password") {
        return Some(Err(problem(
            StatusCode::FORBIDDEN,
            "the admin token cannot do this: it is done in the studio by a person signed in",
        )));
    }
    let email = state.install.admin.as_deref().unwrap_or_default();
    let _ = state.model.users.refresh().await;
    Some(
        state
            .model
            .users
            .get(email)
            .await
            .filter(|u| u.admin && u.deleted.is_none())
            .ok_or_else(|| {
                problem(
                    StatusCode::UNAUTHORIZED,
                    "the installation's admin this token acts as is no longer its admin",
                )
            }),
    )
}

/// The admin token, as the audit log names who asked.
pub(crate) fn named(state: &State, call: &Call) -> Option<Value> {
    carries_admin_token(state, call).then(|| {
        json!({ "kind": "token", "name": "the installation's admin token", "made_by": state.install.admin })
    })
}

/// A new person's account without a password: they sign in another way.
pub(crate) fn passwordless(email: &str, name: &str) -> User {
    User {
        schema: SCHEMA,
        id: crate::model::new_id(),
        email: email.to_owned(),
        name: name.to_owned(),
        password: String::new(),
        generation: 1,
        admin: false,
        created: now(),
        updated: now(),
        deleted: None,
        links: Vec::new(),
        two_factor: None,
        two_factor_pending: None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_token_is_read_trimmed_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("admin.token");
        std::fs::write(&file, format!("{}\n", "a1".repeat(32))).unwrap();
        assert_eq!(read_token(&file).unwrap(), "a1".repeat(32));
        std::fs::write(&file, "short").unwrap();
        assert!(read_token(&file).unwrap_err().contains("32 to 256"));
        std::fs::write(&file, format!("{} {}", "a".repeat(20), "b".repeat(20))).unwrap();
        assert!(read_token(&file).unwrap_err().contains("no spaces"));
        let missing = read_token(&dir.path().join("none")).unwrap_err();
        assert!(missing.contains("cannot read it"), "{missing}");
    }

    #[test]
    fn the_admins_ids_are_the_same_on_every_node_and_look_like_others() {
        let a = fixed_id("admin", "ops@example.com");
        assert_eq!(a, fixed_id("admin", "ops@example.com"));
        assert_ne!(a, fixed_id("workspace", "ops@example.com"));
        assert_ne!(a, fixed_id("admin", "other@example.com"));
        assert_eq!(a.len(), 36);
        assert_eq!(a.chars().nth(14), Some('8'));
    }

    #[test]
    fn a_first_visit_sets_up_only_an_installation_left_to_it() {
        let open = Held {
            passwords: true,
            ..Held::default()
        };
        assert!(open.first_visit_sets_up());
        let unattended = Held {
            admin: Some("ops@example.com".into()),
            passwords: true,
            ..Held::default()
        };
        assert!(!unattended.first_visit_sets_up());
        assert!(!Held::default().first_visit_sets_up(), "no passwords");
        let none = passwordless("a@example.com", "A");
        assert!(
            !crate::auth::password_ok(&none.password, ""),
            "no password opens it"
        );
    }
}
