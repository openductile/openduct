// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Entra ID (Microsoft's directory) as an OpenID Connect provider, with its own rules:
//!
//! - **One tenant**: `tenant` is the directory's id (a GUID). Its issuer is `<cloud>/<tenant>/v2.0`, and a token of
//!   any other tenant is refused.
//! - **Several tenants** only when they are listed: `tenant: organizations` with `tenants: [<id>, ...]`. A token's
//!   `tid` must be one of them, and its issuer that tenant's own. `common` and `consumers` (personal Microsoft
//!   accounts) are refused.
//! - **Who the person is**: the tenant and the object id (`tid`, `oid`), which never change - never the address.
//! - **The address**: `preferred_username` (the user principal name, of a domain the tenant has verified) unless
//!   `email_claim` says otherwise. A guest's (`#EXT#`) is not vouched for; `email` is vouched for only when Entra ID
//!   says its domain is verified (the optional claim `xms_edov`).
//! - **Groups**: the `groups` claim (object ids, unless the app's group claim gives names). A person in more groups
//!   than a token holds (200) gets none in it - Entra ID's "groups overage". The groups are then not known, and a
//!   provider whose rules name groups refuses the sign-in, saying how to fix it in Entra ID.

use serde_json::{Map, Value};

use super::access::{Groups, Identity};
use super::oidc::groups_of;

/// Microsoft's global cloud.
const CLOUD: &str = "https://login.microsoftonline.com";
/// The most tenants listed.
const MAX_TENANTS: usize = 100;

/// What a person in more groups than a token holds is told.
pub(crate) const OVERAGE: &str = "Entra ID did not list your groups in the sign-in, as you are in more of them \
     than it puts in one: your administrator can set the app's group claim to the groups assigned to the \
     application (Entra ID: the app's Token configuration, then Groups claim)";

/// An Entra ID provider's tenant rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entra {
    /// A tenant's id, or `organizations` with `tenants` listed.
    tenant: String,
    tenants: Vec<String>,
    cloud: String,
    /// The issuer of every token, for one tenant.
    fixed: Option<String>,
}

/// Whether `text` is a GUID, as Entra ID writes tenant ids.
fn guid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

impl Entra {
    pub(crate) fn read(
        tenant: Option<&str>,
        tenants: &[String],
        cloud: Option<&str>,
    ) -> Result<Self, String> {
        let tenant = tenant.map(|t| t.trim().to_ascii_lowercase()).unwrap_or_default();
        let tenants: Vec<String> = tenants.iter().map(|t| t.trim().to_ascii_lowercase()).collect();
        if tenants.len() > MAX_TENANTS {
            return Err(format!("tenants: at most {MAX_TENANTS}"));
        }
        match tenant.as_str() {
            "organizations" => {
                if tenants.is_empty() || !tenants.iter().all(|t| guid(t)) {
                    return Err(
                        "tenants: with tenant: organizations, the ids of the tenants whose people may sign in - \
                         people of any other are refused"
                            .to_owned(),
                    );
                }
            }
            "common" | "consumers" => {
                return Err(
                    "tenant: common and consumers let anyone with a Microsoft account sign in: give your \
                     directory's tenant id"
                        .to_owned(),
                );
            }
            t if guid(t) => {
                if !tenants.is_empty() {
                    return Err("tenants: only with tenant: organizations".to_owned());
                }
            }
            _ => {
                return Err(
                    "tenant: the directory (tenant) id, a GUID as Entra ID shows it on the app's Overview"
                        .to_owned(),
                );
            }
        }
        let cloud = cloud.unwrap_or(CLOUD).trim().trim_end_matches('/').to_owned();
        super::web::checked(&cloud, "cloud")?;
        let fixed = (tenant != "organizations").then(|| format!("{cloud}/{tenant}/v2.0"));
        Ok(Self {
            tenant,
            tenants,
            cloud,
            fixed,
        })
    }

    /// Where discovery is read: the tenant's own (or `organizations`') v2.0 settings.
    pub(crate) fn discovery_issuer(&self) -> String {
        format!("{}/{}/v2.0", self.cloud, self.tenant)
    }

    /// Whether a discovery document's issuer is this provider's: the tenant's own, or the template `{tenantid}` for
    /// several tenants.
    pub(crate) fn discovery_fits(&self, issuer: &str) -> bool {
        if self.tenant == "organizations" {
            issuer == format!("{}/{{tenantid}}/v2.0", self.cloud)
        } else {
            issuer == self.discovery_issuer()
        }
    }

    /// The issuer every token must have, for one tenant; `None` for several (each token's own tenant's, checked by
    /// [`Entra::check`]).
    pub(crate) fn fixed_issuer(&self) -> Option<&str> {
        None.or((self.tenant != "organizations").then_some(()))
            .map(|()| "")
            .and(None)
    }

    /// Whether a token's tenant is allowed, and its issuer that tenant's.
    pub(crate) fn check(&self, claims: &Map<String, Value>) -> Result<(), String> {
        let tid = claims
            .get("tid")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let allowed = if self.tenant == "organizations" {
            self.tenants.contains(&tid)
        } else {
            tid == self.tenant
        };
        if !allowed {
            return Err(format!("the ID token is of tenant {tid:?}, which is not allowed"));
        }
        let issuer = claims.get("iss").and_then(Value::as_str).unwrap_or_default();
        if issuer != format!("{}/{tid}/v2.0", self.cloud) {
            return Err(format!("the ID token's issuer {issuer:?} is not its tenant's"));
        }
        if claims
            .get("oid")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            return Err("the ID token has no oid".to_owned());
        }
        Ok(())
    }

    /// Whether Entra ID left the groups out of the token, there being too many.
    pub(crate) fn groups_overage(claims: &Map<String, Value>) -> bool {
        claims
            .get("_claim_names")
            .and_then(Value::as_object)
            .is_some_and(|names| names.contains_key("groups"))
            || claims.get("hasgroups") == Some(&Value::Bool(true))
    }

    /// Who the claims say the person is.
    pub(crate) fn identity(
        &self,
        claims: &Map<String, Value>,
        email_claim: &str,
        name_claim: &str,
        groups_claim: &str,
    ) -> Identity {
        let text = |k: &str| {
            claims
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let email = text(email_claim).to_lowercase();
        let trusted = match email_claim {
            "preferred_username" | "upn" => !email.contains("#ext#"),
            "email" => claims.get("xms_edov") == Some(&Value::Bool(true)),
            _ => false,
        };
        let groups = if Self::groups_overage(claims) {
            Groups::Unknown(OVERAGE.to_owned())
        } else {
            Groups::Known(groups_of(claims.get(groups_claim)))
        };
        Identity {
            subject: format!(
                "{}:{}",
                text("tid").to_ascii_lowercase(),
                text("oid").to_ascii_lowercase()
            ),
            email,
            email_trusted: trusted,
            name: text(name_claim),
            groups,
            name_id: None,
            session: None,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    const TENANT: &str = "72f988bf-86f1-41af-91ab-2d7cd011db47";
    const OTHER: &str = "11111111-2222-3333-4444-555555555555";

    fn claims(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn one_tenant_is_the_default_and_others_are_refused() {
        let e = Entra::read(Some(TENANT), &[], None).unwrap();
        assert_eq!(e.discovery_issuer(), format!("{CLOUD}/{TENANT}/v2.0"));
        assert!(e.discovery_fits(&format!("{CLOUD}/{TENANT}/v2.0")));
        assert!(!e.discovery_fits(&format!("{CLOUD}/{OTHER}/v2.0")));
        let ok = claims(json!({ "tid": TENANT, "oid": "o1", "iss": format!("{CLOUD}/{TENANT}/v2.0") }));
        assert!(e.check(&ok).is_ok());
        let other = claims(json!({ "tid": OTHER, "oid": "o1", "iss": format!("{CLOUD}/{OTHER}/v2.0") }));
        assert!(e.check(&other).unwrap_err().contains("not allowed"));
        let forged = claims(json!({ "tid": TENANT, "oid": "o1", "iss": format!("{CLOUD}/{OTHER}/v2.0") }));
        assert!(e.check(&forged).unwrap_err().contains("not its tenant's"));
        assert!(
            e.check(&claims(
                json!({ "tid": TENANT, "iss": format!("{CLOUD}/{TENANT}/v2.0") })
            ))
            .is_err()
        );
    }

    #[test]
    fn several_tenants_only_when_listed() {
        for (tenant, tenants, says) in [
            ("organizations", vec![], "the ids of the tenants"),
            ("common", vec![], "anyone with a Microsoft account"),
            ("consumers", vec![], "anyone with a Microsoft account"),
            ("contoso.onmicrosoft.com", vec![], "a GUID"),
            (TENANT, vec![OTHER.to_owned()], "only with tenant: organizations"),
        ] {
            let why = Entra::read(Some(tenant), &tenants, None).unwrap_err();
            assert!(why.contains(says), "{tenant}: {why}");
        }
        let e = Entra::read(Some("organizations"), &[OTHER.to_owned()], None).unwrap();
        assert!(e.discovery_fits(&format!("{CLOUD}/{{tenantid}}/v2.0")));
        let listed = claims(json!({ "tid": OTHER, "oid": "o1", "iss": format!("{CLOUD}/{OTHER}/v2.0") }));
        assert!(e.check(&listed).is_ok());
        let unlisted = claims(json!({ "tid": TENANT, "oid": "o1", "iss": format!("{CLOUD}/{TENANT}/v2.0") }));
        assert!(e.check(&unlisted).is_err());
    }

    #[test]
    fn who_the_person_is_and_their_groups() {
        let e = Entra::read(Some(TENANT), &[], None).unwrap();
        let person = e.identity(
            &claims(json!({
                "tid": TENANT, "oid": "OID-1", "preferred_username": "Ann@Contoso.com", "name": "Ann Lee",
                "groups": ["A1B2", "c3d4"],
            })),
            "preferred_username",
            "name",
            "groups",
        );
        assert_eq!(person.subject, format!("{TENANT}:oid-1"));
        assert_eq!(
            (person.email.as_str(), person.email_trusted),
            ("ann@contoso.com", true)
        );
        assert_eq!(
            person.groups,
            Groups::Known(vec!["a1b2".to_owned(), "c3d4".to_owned()])
        );
        let guest = e.identity(
            &claims(json!({ "tid": TENANT, "oid": "o2", "preferred_username": "bob_x.com#EXT#@contoso.onmicrosoft.com" })),
            "preferred_username",
            "name",
            "groups",
        );
        assert!(!guest.email_trusted, "a guest's address is not vouched for");
        let unverified = e.identity(
            &claims(json!({ "email": "ceo@example.com" })),
            "email",
            "name",
            "groups",
        );
        assert!(!unverified.email_trusted);
        let verified = e.identity(
            &claims(json!({ "email": "ann@contoso.com", "xms_edov": true })),
            "email",
            "name",
            "groups",
        );
        assert!(verified.email_trusted);
        let overage = claims(json!({
            "tid": TENANT, "oid": "o3", "preferred_username": "c@contoso.com",
            "_claim_names": { "groups": "src1" },
            "_claim_sources": { "src1": { "endpoint": "https://graph.windows.net/x/users/o3/getMemberObjects" } },
        }));
        assert!(Entra::groups_overage(&overage));
        assert_eq!(
            e.identity(&overage, "preferred_username", "name", "groups")
                .groups,
            Groups::Unknown(OVERAGE.to_owned())
        );
    }
}
