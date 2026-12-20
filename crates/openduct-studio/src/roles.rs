// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Custom roles: a workspace's own named sets of permissions, beside the three built in. A role such as "Builder"
//! may change workflows but not turn them on; "Operator" may run and turn on, never change.
//!
//! - **The permissions** are few and fixed ([`Permission`]). Everyone in a workspace may look at it, as a viewer
//!   does; a permission adds something they may do.
//! - **One table** ([`needed`]) says which permission each request that changes something takes. A request it does
//!   not name is allowed only to a role holding every permission of the built-in role the request asks for - so a
//!   request added later is closed to custom roles until it is named here.
//! - **Editing is not publishing**: a workflow that is on runs what is saved, so saving or deleting one that is on
//!   takes the permission to turn workflows on (workflows.rs).
//! - **No one gives more than they have**: someone managing members through a custom role makes and gives only roles
//!   whose permissions they hold themselves, and never changes their own.

use hyper::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{Member, Role, SCHEMA, member_key, new_id, now};

/// Where the roles are kept, by id.
pub(crate) const ROLES: &str = "__openduct.model.roles";
/// The most custom roles a workspace has.
const MOST: usize = 50;

/// What a role may do beyond looking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Permission {
    /// Make, change, try and delete workflows and pipelines (one that is off).
    EditWorkflows,
    /// Turn workflows and pipelines on and off, promote, roll back, deploy - and change one that is on.
    PublishWorkflows,
    /// Run a workflow by hand, run set-aside records again.
    RunWorkflows,
    /// Add, change and delete credentials; connect apps.
    EditCredentials,
    /// Change lookup files, data tables and variables.
    EditData,
    /// Add and remove members, give roles, make custom roles.
    ManageMembers,
    /// Read the audit log.
    ReadAudit,
    /// Rename the workspace; its alerts, API and MCP tokens, environment, Git, embedding, testing safely, two-factor
    /// requirement.
    ManageSettings,
}

pub(crate) const ALL: &[Permission] = &[
    Permission::EditWorkflows,
    Permission::PublishWorkflows,
    Permission::RunWorkflows,
    Permission::EditCredentials,
    Permission::EditData,
    Permission::ManageMembers,
    Permission::ReadAudit,
    Permission::ManageSettings,
];

/// What a built-in role may do.
pub(crate) fn of_built_in(role: Role) -> Vec<Permission> {
    match role {
        Role::Viewer => Vec::new(),
        Role::Editor => ALL.iter().copied().take(5).collect(),
        Role::Admin => ALL.to_vec(),
    }
}

/// The highest built-in role whose every permission `permissions` holds: what a request not named in [`needed`]
/// is checked against.
pub(crate) fn level(permissions: &[Permission]) -> Role {
    [Role::Admin, Role::Editor]
        .into_iter()
        .find(|r| of_built_in(*r).iter().all(|p| permissions.contains(p)))
        .unwrap_or(Role::Viewer)
}

/// The permission a request takes, if this table names it. Reads take none.
pub(crate) fn needed(method: &Method, path: &str) -> Option<Permission> {
    use Permission as P;
    if matches!(*method, Method::GET | Method::HEAD) {
        return (path == "/api/audit").then_some(P::ReadAudit);
    }
    let parts: Vec<&str> = path
        .strip_prefix("/api/")?
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    Some(match parts.as_slice() {
        ["workflows", _, "active"] | ["pipelines", _, "active"] => P::PublishWorkflows,
        ["cicd", "push" | "promote" | "rollback"] | ["cicd", "git", "deploy"] => P::PublishWorkflows,
        ["workflows", _, "run" | "replay" | "chat"] | ["workflows", _, "failed", ..] => P::RunWorkflows,
        ["workflows", ..]
        | ["pipelines", ..]
        | ["check"]
        | ["test"]
        | ["schedule"]
        | ["apps", "custom", ..]
        | ["forms", ..]
        | ["folders", ..]
        | ["tags", ..]
        | ["yaml", "read" | "written"]
        | ["mcp", "discover"]
        | ["packages"]
        | ["testing", "try"]
        | ["workflow-state", ..] => P::EditWorkflows,
        ["cicd", "git", "save"] => P::EditWorkflows,
        ["credentials", ..] | ["oauth", ..] => P::EditCredentials,
        ["files", ..] | ["tables", ..] | ["variables", ..] | ["links", ..] | ["suppressions"] => P::EditData,
        ["workspaces", _, "members", ..] | ["roles", ..] => P::ManageMembers,
        ["workspaces", _, ..]
        | ["tokens", ..]
        | ["mcp", "tokens", ..]
        | ["cicd", ..]
        | ["embed", ..]
        | ["testing", "settings"]
        | ["assistant", "settings"] => P::ManageSettings,
        _ => return None,
    })
}

/// A workspace's custom role.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CustomRole {
    pub schema: u32,
    pub id: String,
    pub workspace: String,
    pub name: String,
    pub permissions: Vec<Permission>,
    pub updated: u64,
    pub by: String,
    #[serde(default)]
    pub deleted: Option<u64>,
}

/// The custom role a member holds, if it is one of their workspace's that is not removed.
pub(crate) async fn of_member(state: &State, member: &Member) -> Option<CustomRole> {
    let id = member.custom_role.as_deref()?;
    state
        .model
        .roles
        .get(id)
        .await
        .filter(|r| r.deleted.is_none() && r.workspace == member.workspace)
}

/// What `user` holds in `workspace` through a custom role: its permissions, or `None` for a built-in role (or the
/// installation's admin, who is an admin everywhere). A custom role removed leaves no permission.
pub(crate) async fn custom_permissions(
    state: &State,
    user: &crate::model::User,
    workspace: &str,
) -> Option<Vec<Permission>> {
    if user.admin {
        return None;
    }
    let member = state
        .model
        .members
        .get(&member_key(workspace, &user.id))
        .await
        .filter(|m| m.deleted.is_none())?;
    member.custom_role.as_ref()?;
    Some(
        of_member(state, &member)
            .await
            .map(|r| r.permissions)
            .unwrap_or_default(),
    )
}

/// Whether a request asking for built-in role `need` is allowed to someone holding `permissions` through a custom
/// role: by the permission the request takes, or else by the role the permissions amount to.
pub(crate) fn allows(permissions: &[Permission], method: &Method, path: &str, need: Role) -> bool {
    match needed(method, path) {
        Some(p) => permissions.contains(&p),
        None => level(permissions) >= need,
    }
}

/// What someone with `role` (and, through a custom role, `custom`) may do.
pub(crate) fn permissions_of(role: Role, custom: Option<&[Permission]>) -> Vec<Permission> {
    custom.map_or_else(|| of_built_in(role), <[Permission]>::to_vec)
}

/// Refuses a change to something that is on to someone who may not turn things on: what is on runs what is saved.
pub(crate) fn publishing(access: &crate::api::Access, active: bool) -> Result<(), Answer> {
    if active && !access.may(Permission::PublishWorkflows) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "this is on: only someone who may turn workflows on changes it - or turn it off first",
        ));
    }
    Ok(())
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "roles"]) => list(state, call).await,
        (&Method::POST, ["api", "roles"]) => make(state, call, None).await,
        (&Method::PUT, ["api", "roles", id]) => make(state, call, Some(id)).await,
        (&Method::DELETE, ["api", "roles", id]) => remove(state, call, id).await,
        _ => return None,
    })
}

fn shown(role: &CustomRole, members: usize) -> Value {
    json!({ "id": role.id, "name": role.name, "permissions": role.permissions, "level": level(&role.permissions),
            "members": members, "updated": role.updated })
}

/// The workspace's custom role called `name` (in any case): what a sign-in rule's `custom_role` names.
pub(crate) async fn named(state: &State, workspace: &str, name: &str) -> Option<CustomRole> {
    of_workspace(state, workspace)
        .await
        .into_iter()
        .find(|r| r.name.eq_ignore_ascii_case(name.trim()))
}

async fn of_workspace(state: &State, workspace: &str) -> Vec<CustomRole> {
    let _ = state.model.roles.refresh().await;
    let mut out: Vec<CustomRole> = state
        .model
        .roles
        .all()
        .await
        .into_iter()
        .map(|(_, r)| r)
        .filter(|r| r.workspace == workspace && r.deleted.is_none())
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// `GET /api/roles`: the workspace's custom roles and every permission there is, with what each means.
async fn list(state: &State, call: &Call) -> Answer {
    let acc = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let members = state.model.members.all().await;
    let roles: Vec<Value> = of_workspace(state, &acc.workspace.id)
        .await
        .iter()
        .map(|r| {
            let holding = members
                .iter()
                .filter(|(_, m)| m.deleted.is_none() && m.custom_role.as_deref() == Some(r.id.as_str()))
                .count();
            shown(r, holding)
        })
        .collect();
    json(StatusCode::OK, &json!({ "roles": roles, "permissions": ALL }))
}

/// Refuses giving `wanted` to someone who holds less: a custom role's manager gives only what they have.
pub(crate) fn within(have: &[Permission], wanted: &[Permission]) -> Result<(), Answer> {
    if wanted.iter().all(|p| have.contains(p)) {
        Ok(())
    } else {
        Err(problem(
            StatusCode::FORBIDDEN,
            "a role cannot give more than you may do yourself",
        ))
    }
}

/// `POST /api/roles`, `PUT /api/roles/<id>` (`{"name", "permissions"}`): made or changed; its members' level follows.
async fn make(state: &State, call: &Call, id: Option<&str>) -> Answer {
    let acc = match access(state, call, Role::Admin).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let name = crate::api::text(&call.body, "name").trim().to_owned();
    if name.is_empty() || name.chars().count() > 60 {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "name: 1 to 60 characters");
    }
    let Ok(mut permissions) =
        serde_json::from_value::<Vec<Permission>>(call.body.get("permissions").cloned().unwrap_or(json!([])))
    else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "permissions: a list of edit_workflows, publish_workflows, run_workflows, edit_credentials, edit_data, \
             manage_members, read_audit, manage_settings",
        );
    };
    permissions.sort();
    permissions.dedup();
    let have = permissions_of(acc.role, acc.custom.as_deref());
    if let Err(answer) = within(&have, &permissions) {
        return answer;
    }
    let existing = of_workspace(state, &acc.workspace.id).await;
    if existing
        .iter()
        .any(|r| r.name.eq_ignore_ascii_case(&name) && Some(r.id.as_str()) != id)
    {
        return problem(StatusCode::CONFLICT, "a role has this name already");
    }
    let mut role = match id {
        Some(id) => match existing.into_iter().find(|r| r.id == id) {
            Some(r) => r,
            None => return problem(StatusCode::NOT_FOUND, "no such role"),
        },
        None => {
            if existing.len() >= MOST {
                return problem(
                    StatusCode::CONFLICT,
                    &format!("a workspace has at most {MOST} custom roles"),
                );
            }
            CustomRole {
                schema: SCHEMA,
                id: new_id(),
                workspace: acc.workspace.id.clone(),
                name: String::new(),
                permissions: Vec::new(),
                updated: 0,
                by: String::new(),
                deleted: None,
            }
        }
    };
    // Changing a role one holds would be giving oneself more.
    if acc.custom.is_some() && id.is_some() && holds(state, &acc.user.id, &role.id).await {
        return problem(StatusCode::FORBIDDEN, "you cannot change the role you hold");
    }
    role.name = name;
    role.permissions = permissions;
    role.updated = now();
    role.by = acc.user.id.clone();
    if let Err(e) = state.model.roles.put(&role.id, &role).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    if let Err(e) = follow(state, &role).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(
        if id.is_some() {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        },
        &shown(&role, 0),
    )
}

async fn holds(state: &State, user: &str, role: &str) -> bool {
    state
        .model
        .members
        .all()
        .await
        .iter()
        .any(|(_, m)| m.user == user && m.deleted.is_none() && m.custom_role.as_deref() == Some(role))
}

/// The members holding `role` get its level as their role, which pages and lists show.
async fn follow(state: &State, role: &CustomRole) -> Result<(), String> {
    let level = level(&role.permissions);
    for (key, mut member) in state.model.members.all().await {
        if member.custom_role.as_deref() == Some(role.id.as_str())
            && member.deleted.is_none()
            && member.role != level
        {
            member.role = level;
            state.model.members.put(&key, &member).await?;
        }
    }
    Ok(())
}

/// `DELETE /api/roles/<id>`: only a role no one holds.
async fn remove(state: &State, call: &Call, id: &str) -> Answer {
    let acc = match access(state, call, Role::Admin).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let Some(mut role) = of_workspace(state, &acc.workspace.id)
        .await
        .into_iter()
        .find(|r| r.id == id)
    else {
        return problem(StatusCode::NOT_FOUND, "no such role");
    };
    let held = state
        .model
        .members
        .all()
        .await
        .iter()
        .any(|(_, m)| m.deleted.is_none() && m.custom_role.as_deref() == Some(id));
    if held {
        return problem(
            StatusCode::CONFLICT,
            "someone holds this role: give them another first",
        );
    }
    role.deleted = Some(now());
    match state.model.roles.put(id, &role).await {
        Ok(()) => json(StatusCode::OK, &json!({ "removed": id })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// The role a request to add a member or change one asks for: a built-in one (`role`), or a custom one of the
/// workspace's (`custom_role`, its id) - with the level it amounts to.
pub(crate) async fn asked(
    state: &State,
    body: &Value,
    workspace: &str,
) -> Result<(Role, Option<CustomRole>), Answer> {
    if let Some(id) = body
        .get("custom_role")
        .and_then(Value::as_str)
        .filter(|i| !i.is_empty())
    {
        let role = of_workspace(state, workspace)
            .await
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| problem(StatusCode::UNPROCESSABLE_ENTITY, "no such role in this workspace"))?;
        return Ok((level(&role.permissions), Some(role)));
    }
    let role = serde_json::from_value(body.get("role").cloned().unwrap_or(json!("editor")))
        .map_err(|_| problem(StatusCode::UNPROCESSABLE_ENTITY, "role: admin, editor or viewer"))?;
    Ok((role, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Permission as P;

    #[test]
    fn built_in_roles_are_sets_of_permissions_and_a_set_amounts_to_a_role() {
        assert!(of_built_in(Role::Viewer).is_empty());
        assert_eq!(level(&of_built_in(Role::Editor)), Role::Editor);
        assert_eq!(level(&of_built_in(Role::Admin)), Role::Admin);
        assert_eq!(level(&[P::EditWorkflows, P::RunWorkflows]), Role::Viewer);
        assert!(!of_built_in(Role::Editor).contains(&P::ManageMembers));
    }

    #[test]
    fn each_change_takes_its_permission_and_reads_take_none() {
        let post = Method::POST;
        assert_eq!(needed(&Method::PUT, "/api/workflows/w1"), Some(P::EditWorkflows));
        assert_eq!(
            needed(&post, "/api/workflows/w1/active"),
            Some(P::PublishWorkflows)
        );
        assert_eq!(
            needed(&post, "/api/pipelines/p1/active"),
            Some(P::PublishWorkflows)
        );
        assert_eq!(needed(&post, "/api/cicd/promote"), Some(P::PublishWorkflows));
        assert_eq!(needed(&post, "/api/workflows/w1/run"), Some(P::RunWorkflows));
        // Requests main has had since custom roles were first written.
        assert_eq!(needed(&post, "/api/workflows/w1/replay"), Some(P::RunWorkflows));
        assert_eq!(
            needed(&post, "/api/workflows/w1/failed/r1/run"),
            Some(P::RunWorkflows)
        );
        assert_eq!(
            needed(&post, "/api/workflows/w1/versions/3/restore"),
            Some(P::EditWorkflows)
        );
        assert_eq!(needed(&post, "/api/folders"), Some(P::EditWorkflows));
        assert_eq!(needed(&Method::DELETE, "/api/links/l1"), Some(P::EditData));
        assert_eq!(needed(&Method::PUT, "/api/embed"), Some(P::ManageSettings));
        assert_eq!(
            needed(&Method::PUT, "/api/testing/settings"),
            Some(P::ManageSettings)
        );
        assert_eq!(
            needed(&Method::PUT, "/api/workspaces/w/two-factor"),
            Some(P::ManageSettings)
        );
        assert_eq!(needed(&post, "/api/credentials"), Some(P::EditCredentials));
        assert_eq!(needed(&Method::DELETE, "/api/files/rates.csv"), Some(P::EditData));
        assert_eq!(needed(&post, "/api/workspaces/w/members"), Some(P::ManageMembers));
        assert_eq!(
            needed(&Method::PUT, "/api/workspaces/w/alerts"),
            Some(P::ManageSettings)
        );
        assert_eq!(needed(&Method::GET, "/api/workflows"), None);
        assert_eq!(needed(&Method::GET, "/api/audit"), Some(P::ReadAudit));
        assert_eq!(needed(&post, "/api/something-new"), None);
    }

    #[test]
    fn a_builder_changes_workflows_but_does_not_turn_them_on_and_a_new_request_is_closed() {
        let builder = [P::EditWorkflows, P::RunWorkflows];
        assert!(allows(&builder, &Method::PUT, "/api/workflows/w1", Role::Editor));
        assert!(!allows(
            &builder,
            &Method::POST,
            "/api/workflows/w1/active",
            Role::Editor
        ));
        assert!(!allows(&builder, &Method::POST, "/api/credentials", Role::Editor));
        assert!(allows(&builder, &Method::GET, "/api/workflows", Role::Viewer));
        assert!(
            !allows(&builder, &Method::POST, "/api/something-new", Role::Editor),
            "closed until named"
        );
        let editor_and_more = of_built_in(Role::Editor);
        assert!(allows(
            &editor_and_more,
            &Method::POST,
            "/api/something-new",
            Role::Editor
        ));
        assert!(!allows(&[], &Method::GET, "/api/audit", Role::Admin));
    }

    #[test]
    fn no_one_gives_more_than_they_have() {
        assert!(within(&[P::ManageMembers, P::EditWorkflows], &[P::EditWorkflows]).is_ok());
        assert!(within(&[P::ManageMembers], &[P::ManageMembers, P::ReadAudit]).is_err());
        assert!(within(&[], &[]).is_ok());
    }

    #[test]
    fn permissions_are_written_in_plain_snake_case() {
        assert_eq!(
            serde_json::to_value(P::PublishWorkflows).unwrap(),
            json!("publish_workflows")
        );
        assert!(serde_json::from_value::<P>(json!("everything")).is_err());
    }
}
