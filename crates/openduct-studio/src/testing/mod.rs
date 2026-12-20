// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Testing safely: a development or test workspace's runs reach only the people on its test list
//! ([`openduct_flow::send_guard`]). What is kept here is each workspace's side of it:
//!
//! - **its test list** (phone numbers, e-mail addresses and domains, chats), whether test sends are marked `[TEST]`,
//!   and the hosts of messaging services its admin lets an HTTP step reach anyway (`allow_raw`);
//! - **its test customers**, made-up people it tests with, known in every workspace;
//! - **its kept guard checks**: workflows run for real with a recipient not on the list, every send expected held.
//!
//! Whether a workspace holds its sends is its environment's (`development` or `test`, in its delivery settings): a
//! guard with no off switch but marking the workspace production, an admin's act the audit log records. The guards
//! are held here as the settings are now ([`Board`]), read at each send and kept up to date by the studio's sync
//! (a change on another node within seconds, one here at once).
//!
//! The API ([`api`]): `GET|PUT /api/testing/settings`, `GET /api/testing/held` (the sends held, by workflow),
//! `GET /api/testing/seen` (the daily check: test customers met in this workspace's runs), `POST /api/testing/try`
//! (Try the guard), and `POST /api/credentials/<name>/production` (a credential marked a production account).

pub(crate) mod api;
pub(crate) mod checks;

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use openduct_flow::send_guard::identities::{Identities, Identity};
use openduct_flow::send_guard::{Allowed, Guard};
use serde::{Deserialize, Serialize};

use crate::model::Table;

/// Where each workspace's testing settings are kept.
pub(crate) const SETTINGS: &str = "__openduct.model.testing";

/// A workspace's testing settings, as its admins set them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Testing {
    pub schema: u32,
    pub workspace: String,
    /// The test list.
    #[serde(default)]
    pub allow: List,
    /// `[TEST]` at the start of a test send's text and subject: on unless turned off.
    #[serde(default = "on")]
    pub mark: bool,
    /// The hosts of messaging services whose requests no app's action checks, let through all the same.
    #[serde(default)]
    pub allow_raw: Vec<String>,
    /// The workspace's test customers.
    #[serde(default)]
    pub identities: Vec<Person>,
    /// The guard checks kept: run again on request.
    #[serde(default)]
    pub checks: Vec<Check>,
    #[serde(default)]
    pub updated: u64,
    #[serde(default)]
    pub by: String,
}

fn on() -> bool {
    true
}

impl Testing {
    /// A workspace's settings before anyone set them: an empty list, test sends marked.
    pub(crate) fn new(workspace: &str) -> Self {
        Self {
            schema: crate::model::SCHEMA,
            workspace: workspace.to_owned(),
            allow: List::default(),
            mark: true,
            allow_raw: Vec::new(),
            identities: Vec::new(),
            checks: Vec::new(),
            updated: 0,
            by: String::new(),
        }
    }

    /// The guard of a workspace in `environment`, with these settings: an error says what in them is wrong.
    pub(crate) fn guard(&self, environment: Option<&str>) -> Result<Guard, String> {
        let allowed = Allowed::new(
            &self.allow.phones,
            &self.allow.emails,
            &self.allow.domains,
            &self.allow.chats,
        )?;
        let people: Vec<Identity> = self
            .identities
            .iter()
            .map(|p| Identity {
                name: p.name.clone(),
                phones: p.phones.clone(),
                emails: p.emails.clone(),
                ids: p.ids.clone(),
            })
            .collect();
        Ok(Guard {
            environment: environment.map(str::to_owned),
            allowed,
            mark: self.mark,
            raw_hosts: self.allow_raw.clone(),
            identities: Identities::new(&people)?,
        })
    }
}

/// The test list, as it is written.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct List {
    #[serde(default)]
    pub phones: Vec<String>,
    #[serde(default)]
    pub emails: Vec<String>,
    #[serde(default)]
    pub domains: Vec<String>,
    #[serde(default)]
    pub chats: Vec<String>,
}

/// A test customer, as it is written.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Person {
    pub name: String,
    #[serde(default)]
    pub phones: Vec<String>,
    #[serde(default)]
    pub emails: Vec<String>,
    #[serde(default)]
    pub ids: Vec<String>,
}

/// A guard check kept: a workflow, run for real on this record, every send expected held.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Check {
    pub workflow: String,
    /// What it runs on (its recipients made into ones not on the list).
    #[serde(default)]
    pub input: serde_json::Value,
    /// `new customer`, `returning customer`: what the check is of, in the person's words.
    #[serde(default)]
    pub label: String,
    pub by: String,
    pub at: u64,
}

/// Every workspace's guard as its settings are now, read at each send.
#[derive(Debug)]
pub(crate) struct Board {
    pub(crate) settings: Table<Testing>,
    now: RwLock<BTreeMap<String, Arc<Guard>>>,
}

impl Board {
    pub(crate) async fn open(broker: &str) -> Result<Self, String> {
        Ok(Self {
            settings: Table::open(broker, SETTINGS).await?,
            now: RwLock::new(BTreeMap::new()),
        })
    }

    /// A workspace's settings: those kept, or the first ones.
    pub(crate) async fn of(&self, workspace: &str) -> Testing {
        let _ = self.settings.refresh().await;
        self.settings
            .get(workspace)
            .await
            .unwrap_or_else(|| Testing::new(workspace))
    }

    /// Every workspace's guard made again from the settings kept and the workspaces' environments.
    pub(crate) async fn sync(&self, cicd: &crate::cicd::Store) {
        let _ = self.settings.refresh().await;
        let _ = cicd.settings.refresh().await;
        let environments: BTreeMap<String, Option<String>> = cicd
            .settings
            .all()
            .await
            .into_iter()
            .map(|(ws, d)| (ws, d.environment))
            .collect();
        let kept: BTreeMap<String, Testing> = self.settings.all().await.into_iter().collect();
        let mut guards = BTreeMap::new();
        for ws in environments.keys().chain(kept.keys()) {
            let environment = environments.get(ws).cloned().flatten();
            let testing = kept.get(ws).cloned().unwrap_or_else(|| Testing::new(ws));
            let guard = testing.guard(environment.as_deref()).unwrap_or_else(|e| {
                // Settings that no longer read (a rule tightened since): the list is empty, so every send is held.
                tracing::warn!(workspace = %ws, error = %e, "a workspace's test list cannot be read: nothing goes");
                Guard {
                    environment: environment.clone(),
                    mark: true,
                    ..Guard::default()
                }
            });
            if guard.holds() || !guard.identities.is_empty() {
                guards.insert(ws.clone(), Arc::new(guard));
            }
        }
        if let Ok(mut now) = self.now.write() {
            *now = guards;
        }
    }

    /// A workspace's guard now.
    pub(crate) fn guard(&self, workspace: &str) -> Option<Arc<Guard>> {
        self.now.read().ok()?.get(workspace).cloned()
    }
}

/// A workspace's guard, as its runs' effects read it at each send.
#[derive(Debug)]
pub(crate) struct Watched {
    pub(crate) board: Arc<Board>,
    pub(crate) workspace: String,
}

impl openduct_flow::send_guard::Source for Watched {
    fn guard(&self) -> Option<Arc<Guard>> {
        self.board.guard(&self.workspace)
    }
}
