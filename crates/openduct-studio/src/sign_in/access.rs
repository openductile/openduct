// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Who a person a provider signed in is here, and what they may do - decided again at every sign-in:
//!
//! - **The account** is found by who the person is at the provider (a [`Link`]: OpenID Connect's subject, Entra ID's
//!   tenant and object id, SAML's NameID, a directory entry's GUID), never by an address alone. The first time, an
//!   account with the person's e-mail address is linked to them only when the provider vouches for that address;
//!   else a new account is made (unless only invited people come in).
//! - **Roles** come from the provider's groups, as the sign-in file's rules say: the installation's admin, and a role
//!   in a workspace. What a provider gave, it takes back when its groups no longer give it; a role a workspace's admin
//!   gave by hand is left as it is. A person no rule lets in is refused, and their account loses what the provider
//!   gave and every session it has.

use serde_json::json;

use super::settings::{Access, Grant, Rule};
use crate::State;
use crate::model::{Link, Member, Role, SCHEMA, User, member_key, new_id, now};

/// What a membership a provider gave is marked with (`Member::by`).
pub(crate) fn given_by(provider: &str) -> String {
    format!("sign-in:{provider}")
}

/// The groups a person is in, as the provider said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Groups {
    /// These (names, ids or DNs, in small letters).
    Known(Vec<String>),
    /// The provider did not say, and why (Entra ID's groups overage).
    Unknown(String),
}

/// Who a provider says a person is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Identity {
    /// Who the person is at the provider, as it never changes.
    pub subject: String,
    /// Their e-mail address, in small letters.
    pub email: String,
    /// Whether the provider vouches for the address.
    pub email_trusted: bool,
    pub name: String,
    pub groups: Groups,
    /// SAML: the NameID and the session index, for signing out at the provider.
    pub name_id: Option<String>,
    pub session: Option<String>,
}

/// Why a person is not let in: words for them, and more for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused {
    pub words: String,
    pub detail: String,
}

impl Refused {
    pub(crate) fn new(words: &str, detail: impl Into<String>) -> Self {
        Self {
            words: words.to_owned(),
            detail: detail.into(),
        }
    }
}

/// What the rules give a person in `groups`: whether any rule lets them in, the installation's admin, and roles by
/// workspace (as the rules name them). Two built-in roles in one workspace are the higher; a custom role is listed
/// beside them, and [`memberships`] keeps the one that allows more.
fn given(rules: &[Rule], groups: &[String]) -> (bool, bool, Vec<(String, Grant)>) {
    let mut matched = false;
    let mut admin = false;
    let mut roles: Vec<(String, Grant)> = Vec::new();
    for rule in rules {
        if rule.group != "*" && !groups.contains(&rule.group) {
            continue;
        }
        matched = true;
        admin |= rule.admin;
        if let Some((workspace, grant)) = &rule.workspace {
            let built_in = roles
                .iter_mut()
                .find(|(w, g)| w == workspace && matches!(g, Grant::Role(_)));
            match (built_in, grant) {
                (Some((_, Grant::Role(kept))), Grant::Role(role)) => *kept = (*kept).max(*role),
                _ => roles.push((workspace.clone(), grant.clone())),
            }
        }
    }
    (matched, admin, roles)
}

/// The e-mail address `identity` brings, checked against what the provider's settings ask.
fn address(identity: &Identity, access: &Access) -> Result<String, Refused> {
    let email = identity.email.trim().to_lowercase();
    if crate::api::details_problem(&email, "x").is_some() {
        return Err(Refused::new(
            "your account at the provider has no e-mail address this studio can use: ask your administrator",
            format!("the provider gave no usable e-mail address ({email:?})"),
        ));
    }
    if !identity.email_trusted {
        return Err(Refused::new(
            "the provider did not confirm your e-mail address: confirm it there, or ask your administrator",
            format!("{email}: the provider did not vouch for the address"),
        ));
    }
    domain_taken(&email, access)?;
    Ok(email)
}

/// Whether `email` is of a domain the provider's settings take (any, when they name none).
fn domain_taken(email: &str, access: &Access) -> Result<(), Refused> {
    let domain = email.rsplit('@').next().unwrap_or_default();
    if !access.email_domains.is_empty() && !access.email_domains.iter().any(|d| d == domain) {
        return Err(Refused::new(
            "your account's e-mail address is not one this studio takes: ask your administrator",
            format!("{email}: not of the domains the provider's settings allow"),
        ));
    }
    Ok(())
}

/// The account of the person `identity` describes, signed in through provider `provider`, with what the rules give
/// them; or why they are not let in.
pub(crate) async fn admit(
    state: &State,
    provider: &str,
    access: &Access,
    identity: &Identity,
) -> Result<User, Refused> {
    let unavailable =
        |e: String| Refused::new("the studio cannot keep the sign-in now: try again in a minute", e);
    if let Err(e) = state.model.users.refresh().await {
        return Err(unavailable(e));
    }
    // A studio waiting for its first visit's setup is set up by that visit alone.
    if state.install.first_visit_sets_up() && state.model.users.is_empty().await {
        return Err(Refused::new(
            "this studio is not set up yet: its owner makes the first account",
            "a sign-in through a provider before the studio was set up",
        ));
    }
    let linked = state.model.users.all().await.into_iter().find(|(_, u)| {
        u.links
            .iter()
            .any(|l| l.provider == provider && l.subject == identity.subject)
    });
    let groups = match &identity.groups {
        Groups::Known(g) => Some(g.clone()),
        Groups::Unknown(_) => None,
    };
    let needs_groups = access.roles.iter().any(|r| r.group != "*");
    let (matched, admin, roles) = match (&groups, needs_groups) {
        (Some(g), _) => given(&access.roles, g),
        (None, false) => given(&access.roles, &[]),
        (None, true) => {
            let why = match &identity.groups {
                Groups::Unknown(why) => why.clone(),
                Groups::Known(_) => String::new(),
            };
            if let Some((_, user)) = &linked {
                take_back(state, provider, user.clone()).await;
            }
            return Err(Refused::new(
                &why,
                format!("{}: the groups were not known ({why})", identity.subject),
            ));
        }
    };
    if !access.roles.is_empty() && !matched {
        if let Some((_, user)) = &linked {
            take_back(state, provider, user.clone()).await;
        }
        return Err(Refused::new(
            "your account at the provider is not in a group this studio lets in: ask your administrator",
            format!("{}: in none of the groups the rules name", identity.subject),
        ));
    }
    let user = match linked {
        Some((_, user)) if user.deleted.is_some() => {
            return Err(Refused::new(
                "your account here was removed: ask an administrator",
                format!("{}: the account was removed", user.email),
            ));
        }
        Some((_, user)) => {
            // The domains are held to at every sign-in: an address the provider moved elsewhere is refused.
            domain_taken(&identity.email.trim().to_lowercase(), access)?;
            user
        }
        None => first_time(state, provider, access, identity).await?,
    };
    keep(state, provider, identity, user, admin, &roles)
        .await
        .map_err(unavailable)
}

/// The account a person signing in for the first time through `provider` is: one with their address (when the
/// provider vouches for it and it is linked to no one else there), or a new one.
async fn first_time(
    state: &State,
    provider: &str,
    access: &Access,
    identity: &Identity,
) -> Result<User, Refused> {
    let email = address(identity, access)?;
    match state.model.users.get(&email).await {
        Some(user) if user.deleted.is_some() => Err(Refused::new(
            "your account here was removed: ask an administrator",
            format!("{email}: the account was removed"),
        )),
        Some(user) if user.links.iter().any(|l| l.provider == provider) => Err(Refused::new(
            "this e-mail address already belongs to another account at the provider: ask your administrator",
            format!("{email}: linked to another person at {provider}"),
        )),
        Some(user) => Ok(user),
        None if !access.create => Err(Refused::new(
            "this studio has no account for you yet: ask its administrator to add you",
            format!("{email}: not invited, and the provider makes no accounts"),
        )),
        None => {
            let name = if identity.name.trim().is_empty() {
                email.split('@').next().unwrap_or_default().to_owned()
            } else {
                identity.name.trim().chars().take(100).collect()
            };
            let mut user = crate::install::passwordless(&email, &name);
            user.id = new_id();
            Ok(user)
        }
    }
}

/// Keeps `user` as the provider now says: linked, named, the admin when its groups say, and the workspaces' roles
/// it gives - and none it gave before and no longer does.
async fn keep(
    state: &State,
    provider: &str,
    identity: &Identity,
    mut user: User,
    admin: bool,
    roles: &[(String, Grant)],
) -> Result<User, String> {
    let mut link = user
        .links
        .iter()
        .find(|l| l.provider == provider)
        .cloned()
        .unwrap_or(Link {
            provider: provider.to_owned(),
            subject: identity.subject.clone(),
            admin: false,
            name_id: None,
            session: None,
        });
    if admin && !user.admin {
        user.admin = true;
        link.admin = true;
    } else if !admin && link.admin {
        // The provider made them the admin, and no longer does.
        user.admin = false;
        link.admin = false;
    }
    link.name_id.clone_from(&identity.name_id);
    link.session.clone_from(&identity.session);
    user.links.retain(|l| l.provider != provider);
    user.links.push(link);
    let name = identity.name.trim();
    if !name.is_empty() && name.chars().count() <= 100 {
        name.clone_into(&mut user.name);
    }
    user.updated = now();
    state.model.users.put(&user.email.clone(), &user).await?;
    memberships(state, provider, &user, roles).await?;
    Ok(user)
}

/// The role a rule's grant amounts to in `workspace` (its id): how much it allows, whether it is built in, the
/// built-in role (a custom role's level), and the custom role's id. `None`: a custom role the workspace has not.
async fn resolved(
    state: &State,
    workspace: &str,
    grant: &Grant,
) -> Option<(usize, bool, Role, Option<String>)> {
    match grant {
        Grant::Role(role) => Some((crate::roles::of_built_in(*role).len(), true, *role, None)),
        Grant::Custom(name) => {
            let role = crate::roles::named(state, workspace, name).await?;
            let level = crate::roles::level(&role.permissions);
            Some((role.permissions.len(), false, level, Some(role.id)))
        }
    }
}

/// A workspace's id, how much the role kept there allows (and whether it is built in), the role, the custom role.
type Chosen = (String, (usize, bool), Role, Option<String>);

/// The workspaces' roles `user` has from `provider`, made to be `roles`. Where two rules give roles in one workspace,
/// the one that allows more is kept - a built-in one when they allow as much.
async fn memberships(
    state: &State,
    provider: &str,
    user: &User,
    roles: &[(String, Grant)],
) -> Result<(), String> {
    let by = given_by(provider);
    let workspaces = state.model.workspaces.all().await;
    let mut chosen: Vec<Chosen> = Vec::new();
    for (named, grant) in roles {
        let by_id = workspaces
            .iter()
            .find(|(_, w)| w.deleted.is_none() && w.id == *named);
        let by_name: Vec<_> = workspaces
            .iter()
            .filter(|(_, w)| w.deleted.is_none() && w.name == *named)
            .collect();
        let found = by_id.or(match by_name.as_slice() {
            [one] => Some(*one),
            _ => None,
        });
        let Some((_, w)) = found else {
            tracing::warn!(
                workspace = named,
                provider,
                "a sign-in rule names a workspace there is not exactly one of: no role given in it"
            );
            continue;
        };
        let Some((allows, built_in, role, custom)) = resolved(state, &w.id, grant).await else {
            tracing::warn!(
                workspace = named,
                provider,
                "a sign-in rule names a custom role the workspace has not: no role given by it"
            );
            continue;
        };
        let key = (allows, built_in);
        match chosen.iter_mut().find(|(id, ..)| *id == w.id) {
            Some(kept) if key > kept.1 => *kept = (w.id.clone(), key, role, custom),
            Some(_) => {}
            None => chosen.push((w.id.clone(), key, role, custom)),
        }
    }
    let wanted: Vec<(String, Role, Option<String>)> = chosen
        .into_iter()
        .map(|(w, _, role, custom)| (w, role, custom))
        .collect();
    let members = state.model.members.all().await;
    for (workspace, role, custom) in &wanted {
        let key = member_key(workspace, &user.id);
        let existing = members.iter().find(|(k, _)| *k == key).map(|(_, m)| m);
        match existing {
            // A role a workspace's admin gave is theirs to change; one a provider gave is the role the provider signed
            // in through now gives.
            Some(m) if m.deleted.is_none() && !m.by.starts_with("sign-in:") => continue,
            Some(m) if m.deleted.is_none() && m.by == by && m.role == *role && m.custom_role == *custom => {
                continue;
            }
            _ => {}
        }
        let member = Member {
            schema: SCHEMA,
            workspace: workspace.clone(),
            user: user.id.clone(),
            role: *role,
            added: now(),
            by: by.clone(),
            deleted: None,
            custom_role: custom.clone(),
        };
        state.model.members.put(&key, &member).await?;
    }
    for (key, member) in members {
        let gone = member.user == user.id
            && member.by == by
            && member.deleted.is_none()
            && !wanted.iter().any(|(w, ..)| *w == member.workspace);
        if gone {
            let mut member = member;
            member.deleted = Some(now());
            state.model.members.put(&key, &member).await?;
        }
    }
    Ok(())
}

/// A person the provider signed in, whom the rules no longer let in: what the provider gave is taken back, and every
/// session of the account ends.
async fn take_back(state: &State, provider: &str, mut user: User) {
    if let Some(link) = user.links.iter_mut().find(|l| l.provider == provider)
        && link.admin
    {
        link.admin = false;
        user.admin = false;
    }
    user.generation += 1;
    user.updated = now();
    let kept = async {
        state.model.users.put(&user.email.clone(), &user).await?;
        memberships(state, provider, &user, &[]).await
    };
    if let Err(e) = kept.await {
        tracing::warn!(
            error = e,
            provider,
            "what a provider gave could not be taken back"
        );
    } else {
        tracing::info!(
            email = %user.email,
            provider,
            "a person the provider's groups no longer let in: their roles from it and their sessions ended"
        );
    }
}

/// What the audit log keeps of a sign-in through a provider.
pub(crate) fn said(provider: &str, email: &str) -> serde_json::Value {
    json!({ "provider": provider, "email": email })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn rule(group: &str, admin: bool, workspace: Option<(&str, Role)>) -> Rule {
        Rule {
            group: group.to_owned(),
            admin,
            workspace: workspace.map(|(w, r)| (w.to_owned(), Grant::Role(r))),
        }
    }

    #[test]
    fn rules_give_the_most_any_matching_group_gives() {
        let rules = [
            rule("admins", true, None),
            rule("engineering", false, Some(("Engineering", Role::Editor))),
            rule("leads", false, Some(("Engineering", Role::Admin))),
            rule("*", false, Some(("Everyone", Role::Viewer))),
        ];
        let groups = |g: &[&str]| g.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            given(&rules, &groups(&["engineering"])),
            (
                true,
                false,
                vec![
                    ("Engineering".to_owned(), Grant::Role(Role::Editor)),
                    ("Everyone".to_owned(), Grant::Role(Role::Viewer))
                ]
            )
        );
        let (_, admin, roles) = given(&rules, &groups(&["engineering", "leads", "admins"]));
        assert!(admin);
        assert_eq!(roles[0], ("Engineering".to_owned(), Grant::Role(Role::Admin)));
        // A custom role is listed beside the built-in ones of its workspace, for the one that allows more to be kept.
        let custom = Rule {
            group: "ops".to_owned(),
            admin: false,
            workspace: Some(("Engineering".to_owned(), Grant::Custom("Operator".to_owned()))),
        };
        let mixed = [rules[1].clone(), custom];
        let (_, _, roles) = given(&mixed, &groups(&["engineering", "ops"]));
        assert_eq!(
            roles,
            vec![
                ("Engineering".to_owned(), Grant::Role(Role::Editor)),
                ("Engineering".to_owned(), Grant::Custom("Operator".to_owned()))
            ]
        );
        let only = [rule("engineering", false, Some(("Engineering", Role::Editor)))];
        assert_eq!(given(&only, &groups(&["sales"])), (false, false, vec![]));
    }

    fn identity(email: &str, trusted: bool) -> Identity {
        Identity {
            subject: "s1".to_owned(),
            email: email.to_owned(),
            email_trusted: trusted,
            name: "Ann".to_owned(),
            groups: Groups::Known(vec![]),
            name_id: None,
            session: None,
        }
    }

    fn access(domains: &[&str]) -> Access {
        Access {
            create: true,
            email_domains: domains.iter().map(|d| (*d).to_owned()).collect(),
            roles: vec![],
            session: std::time::Duration::from_secs(3600),
        }
    }

    #[test]
    fn an_address_is_taken_only_when_the_provider_vouches_for_it() {
        assert_eq!(
            address(&identity("Ann@Example.com", true), &access(&[])).unwrap(),
            "ann@example.com"
        );
        let why = address(&identity("ann@example.com", false), &access(&[])).unwrap_err();
        assert!(why.words.contains("did not confirm"), "{why:?}");
        let why = address(&identity("ann@other.example", true), &access(&["example.com"])).unwrap_err();
        assert!(why.words.contains("not one this studio takes"), "{why:?}");
        assert!(address(&identity("ann@example.com", true), &access(&["example.com"])).is_ok());
        let why = address(&identity("", true), &access(&[])).unwrap_err();
        assert!(why.words.contains("no e-mail address"), "{why:?}");
        // At every later sign-in too: the domains alone (the account is already linked).
        assert!(domain_taken("ann@example.com", &access(&["example.com"])).is_ok());
        assert!(domain_taken("ann@elsewhere.example", &access(&["example.com"])).is_err());
        assert!(domain_taken("ann@elsewhere.example", &access(&[])).is_ok());
    }
}
