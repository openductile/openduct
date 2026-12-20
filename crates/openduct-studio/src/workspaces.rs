// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Workspaces and their members: an agency keeps one workspace for each client, its workflows, credentials, files
//! and runs apart from every other's. The installation's admin makes and removes workspaces; a workspace's admin
//! adds and removes its members (a new person is given an account, with a first password to change).

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use crate::State;
use crate::api::{account_problem, changing, details_problem, new_user, signed_in, text};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Member, Role, SCHEMA, Workspace, member_key, new_id, now};
use crate::roles::Permission;

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "workspaces"]) => list(state, call).await,
        (&Method::POST, ["api", "workspaces"]) => create(state, call).await,
        (&Method::PUT, ["api", "workspaces", id]) => rename(state, call, id).await,
        (&Method::DELETE, ["api", "workspaces", id]) => remove(state, call, id).await,
        (&Method::GET, ["api", "workspaces", id, "members"]) => members(state, call, id).await,
        (_, ["api", "workspaces", id, "alerts", ..]) => return crate::alerts::route(state, call, id).await,
        (&Method::POST, ["api", "workspaces", id, "members"]) => add_member(state, call, id).await,
        (&Method::PUT, ["api", "workspaces", id, "members", user]) => set_role(state, call, id, user).await,
        (&Method::DELETE, ["api", "workspaces", id, "members", user]) => {
            remove_member(state, call, id, user).await
        }
        _ => return None,
    })
}

async fn list(state: &State, call: &Call) -> Answer {
    let (user, _) = match signed_in(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    let _ = state.model.workspaces.refresh().await;
    let _ = state.model.members.refresh().await;
    let workspaces: Vec<Value> = state
        .model
        .workspaces_of(&user)
        .await
        .into_iter()
        .map(|(w, role)| json!({ "id": w.id, "name": w.name, "role": role, "created": w.created }))
        .collect();
    json(StatusCode::OK, &json!({ "workspaces": workspaces }))
}

fn name_problem(name: &str) -> Option<&'static str> {
    (name.trim().is_empty() || name.chars().count() > 100).then_some("name: 1 to 100 characters")
}

async fn create(state: &State, call: &Call) -> Answer {
    let (user, _) = match changing(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    if !user.admin {
        return problem(
            StatusCode::FORBIDDEN,
            "only the installation's admin makes workspaces",
        );
    }
    let name = text(&call.body, "name").trim().to_owned();
    if let Some(why) = name_problem(&name) {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, why);
    }
    let workspace = Workspace {
        schema: SCHEMA,
        id: new_id(),
        name,
        created: now(),
        updated: now(),
        deleted: None,
        alerts: Vec::new(),
        two_factor_required: false,
    };
    if let Err(e) = state.model.workspaces.put(&workspace.id, &workspace).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(
        StatusCode::CREATED,
        &json!({ "id": workspace.id, "name": workspace.name, "role": Role::Admin }),
    )
}

/// The signed-in user, as an admin of workspace `id` (the change's token checked) - or someone whose custom role
/// allows this request there - with what they may do; the refusal if not.
async fn admin_of(
    state: &State,
    call: &Call,
    id: &str,
) -> Result<(crate::model::User, Workspace, Vec<Permission>), Answer> {
    let (user, cookie) = changing(state, call).await?;
    let found = state
        .model
        .workspaces_of(&user)
        .await
        .into_iter()
        .find(|(w, _)| w.id == id);
    let Some((w, role)) = found else {
        return Err(problem(StatusCode::NOT_FOUND, "no such workspace"));
    };
    crate::two_factor::open_to(state, &cookie, &w)?; // two-factor sign-in
    // custom roles: a member who manages members, or the workspace's settings, through a role of its own.
    let custom = crate::roles::custom_permissions(state, &user, id).await;
    let allowed = match &custom {
        Some(p) => crate::roles::allows(p, &call.method, &call.path, Role::Admin),
        None => role == Role::Admin,
    };
    if !allowed {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "this needs an admin's role in the workspace",
        ));
    }
    let may = crate::roles::permissions_of(role, custom.as_deref());
    Ok((user, w, may))
}

async fn rename(state: &State, call: &Call, id: &str) -> Answer {
    let (_, mut workspace, _) = match admin_of(state, call, id).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let name = text(&call.body, "name").trim().to_owned();
    if let Some(why) = name_problem(&name) {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, why);
    }
    workspace.name = name;
    workspace.updated = now();
    match state.model.workspaces.put(id, &workspace).await {
        Ok(()) => json(StatusCode::OK, &json!({ "id": id, "name": workspace.name })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

async fn remove(state: &State, call: &Call, id: &str) -> Answer {
    let (user, mut workspace, _) = match admin_of(state, call, id).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    if !user.admin {
        return problem(
            StatusCode::FORBIDDEN,
            "only the installation's admin removes workspaces",
        );
    }
    let running = state
        .model
        .workflows
        .all()
        .await
        .iter()
        .any(|(_, w)| w.workspace == id && w.active && w.deleted.is_none());
    if running {
        return problem(
            StatusCode::CONFLICT,
            "make the workspace's workflows drafts first",
        );
    }
    // The installation keeps one workspace at least: the studio has nowhere to be without one.
    let others = state
        .model
        .workspaces
        .all()
        .await
        .iter()
        .any(|(other, w)| other != id && w.deleted.is_none());
    if !others {
        return problem(
            StatusCode::CONFLICT,
            "the last workspace stays: make another before removing this one",
        );
    }
    workspace.deleted = Some(now());
    match state.model.workspaces.put(id, &workspace).await {
        Ok(()) => json(StatusCode::OK, &json!({ "removed": id })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

async fn members(state: &State, call: &Call, id: &str) -> Answer {
    let (user, cookie) = match signed_in(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    let Some((workspace, _)) = state
        .model
        .workspaces_of(&user)
        .await
        .into_iter()
        .find(|(w, _)| w.id == id)
    else {
        return problem(StatusCode::NOT_FOUND, "no such workspace");
    };
    if let Err(answer) = crate::two_factor::open_to(state, &cookie, &workspace) {
        return answer; // two-factor sign-in
    }
    let users = state.model.users.all().await;
    let out: Vec<Value> = state
        .model
        .members
        .all()
        .await
        .into_iter()
        .filter(|(_, m)| m.workspace == id && m.deleted.is_none())
        .filter_map(|(_, m)| {
            users
                .iter()
                .find(|(_, u)| u.id == m.user && u.deleted.is_none())
                .map(|(_, u)| {
                    json!({ "user": u.id, "email": u.email, "name": u.name, "role": m.role,
                            "custom_role": m.custom_role, "by_groups": m.by.starts_with("sign-in:") })
                })
        })
        .collect();
    json(StatusCode::OK, &json!({ "members": out }))
}

/// The role a request gives, which the giver must hold every permission of (custom roles: no one gives more than
/// they have).
async fn given(
    state: &State,
    call: &Call,
    id: &str,
    may: &[Permission],
) -> Result<(Role, Option<String>), Answer> {
    let (role, custom) = crate::roles::asked(state, &call.body, id).await?;
    let gives = custom
        .as_ref()
        .map_or_else(|| crate::roles::of_built_in(role), |c| c.permissions.clone());
    crate::roles::within(may, &gives)?;
    Ok((role, custom.map(|c| c.id)))
}

async fn add_member(state: &State, call: &Call, id: &str) -> Answer {
    let (admin, _, may) = match admin_of(state, call, id).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let (role, custom_role) = match given(state, call, id, &may).await {
        Ok(r) => r,
        Err(answer) => return answer,
    };
    let email = text(&call.body, "email").trim().to_ascii_lowercase();
    let _ = state.model.users.refresh().await;
    let user = match state
        .model
        .users
        .get(&email)
        .await
        .filter(|u| u.deleted.is_none())
    {
        Some(u) => u,
        None => {
            // Someone new: an account, with the first password the admin gives them to change.
            let name = text(&call.body, "name").trim().to_owned();
            let password = text(&call.body, "password").to_owned();
            // unattended setup: where the studio takes no passwords, the account has none: they sign in another way.
            // Signing in through an identity provider: someone added with no password signs in through it.
            let passwords = state.install.passwords()
                && !(crate::sign_in::any(state) && text(&call.body, "password").is_empty());
            let why = if passwords {
                account_problem(&email, &name, &password)
            } else {
                details_problem(&email, &name)
            };
            if let Some(why) = why {
                return problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("a new person needs {why}"),
                );
            }
            let user = if passwords {
                match new_user(&email, &name, &password, false).await {
                    Ok(u) => u,
                    Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
                }
            } else {
                crate::install::passwordless(&email, &name)
            };
            if let Err(e) = state.model.users.put(&email, &user).await {
                return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
            }
            user
        }
    };
    let member = Member {
        schema: SCHEMA,
        workspace: id.to_owned(),
        user: user.id.clone(),
        role,
        added: now(),
        by: admin.id,
        deleted: None,
        custom_role,
    };
    match state.model.members.put(&member_key(id, &user.id), &member).await {
        Ok(()) => json(
            StatusCode::CREATED,
            &json!({ "user": user.id, "email": user.email, "name": user.name, "role": role, "custom_role": member.custom_role }),
        ),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

async fn set_role(state: &State, call: &Call, id: &str, user: &str) -> Answer {
    let (admin, _, may) = match admin_of(state, call, id).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    // custom roles: someone who manages members through a role of their own does not change their own.
    if admin.id == user && may.len() < crate::roles::ALL.len() {
        return problem(StatusCode::FORBIDDEN, "ask another admin to change your own role");
    }
    let (role, custom_role) = match given(state, call, id, &may).await {
        Ok(r) => r,
        Err(answer) => return answer,
    };
    let key = member_key(id, user);
    let Some(mut member) = state
        .model
        .members
        .get(&key)
        .await
        .filter(|m| m.deleted.is_none())
    else {
        return problem(StatusCode::NOT_FOUND, "not a member of the workspace");
    };
    member.role = role;
    member.custom_role.clone_from(&custom_role);
    match state.model.members.put(&key, &member).await {
        Ok(()) => json(
            StatusCode::OK,
            &json!({ "user": user, "role": role, "custom_role": custom_role }),
        ),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

async fn remove_member(state: &State, call: &Call, id: &str, user: &str) -> Answer {
    let (admin, _, _) = match admin_of(state, call, id).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    if admin.id == user {
        return problem(
            StatusCode::CONFLICT,
            "an admin cannot remove themselves: ask another admin",
        );
    }
    let key = member_key(id, user);
    let Some(mut member) = state
        .model
        .members
        .get(&key)
        .await
        .filter(|m| m.deleted.is_none())
    else {
        return problem(StatusCode::NOT_FOUND, "not a member of the workspace");
    };
    member.deleted = Some(now());
    match state.model.members.put(&key, &member).await {
        Ok(()) => json(StatusCode::OK, &json!({ "removed": user })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}
