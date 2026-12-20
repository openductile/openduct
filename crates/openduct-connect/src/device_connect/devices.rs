// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Devices on Device Connect for a workflow: an agent's device tools and the `device_connect` step call them through
//! [`Devices`], and a trigger hears their events through [`Devices::events`] - on a workspace's `nats` credential,
//! which [`Reach`] holds.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value as Json};
use tokio::sync::mpsc;

use super::{Wanted, address, auth, rpc, subscribed};
use crate::nats::{self, Client, Message};

/// Devices on Device Connect, for an agent: where the NATS server is and how to sign in, as a workspace's `nats`
/// credential holds them.
#[derive(Debug, Default, Clone)]
pub struct Reach {
    pub url: String,
    pub tenant: String,
    pub token: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    /// A `.creds` file's text.
    pub creds: Option<String>,
    pub nkey_seed: Option<String>,
    /// A CA's certificates (PEM), trusted instead of the system's.
    pub ca: Option<String>,
    /// How long connecting, and a call's answer, may take.
    pub timeout: Duration,
    /// Whether the server may be on this machine's own network.
    pub private_network: bool,
}

/// A connection to Device Connect's NATS server, for an agent's tools.
#[derive(Debug)]
pub struct Devices {
    client: Client,
    tenant: String,
    wait: Duration,
}

impl Devices {
    /// Connect and sign in.
    pub async fn connect(reach: &Reach) -> Result<Self, String> {
        let (host, port, tls_named) = address(reach.url.trim()).ok_or_else(|| {
            format!(
                "{:?} is not a NATS server's address, nats://host:4222 (or tls://)",
                reach.url
            )
        })?;
        if !reach.private_network
            && let Some(why) = crate::reach::host_refused(&host, port, "workflows")
        {
            return Err(why);
        }
        if !nats::proto::token_fits(&reach.tenant) {
            return Err(format!(
                "{:?} is not a tenant's name (no dots or spaces)",
                reach.tenant
            ));
        }
        let tls = if tls_named || reach.ca.is_some() {
            Some(Arc::new(crate::tls::built(reach.ca.as_deref(), None, &|n| {
                format!("the credential's {n}")
            })?))
        } else {
            None
        };
        let user = match (&reach.username, &reach.password) {
            (Some(u), Some(p)) => Some((u.clone(), p.clone())),
            (None, None) => None,
            _ => return Err("the credential's username and password go together".to_owned()),
        };
        let auth = auth(
            reach.creds.clone(),
            reach.nkey_seed.clone(),
            reach.token.clone(),
            user,
            &|n| format!("the credential's {n}"),
        )?;
        let options = nats::Options {
            host,
            port,
            tls,
            auth: Arc::new(auth),
            name: "openduct-agent".to_owned(),
            wait: reach.timeout,
        };
        let client = Client::connect(&options).await.map_err(|(_, why)| why)?;
        Ok(Self {
            client,
            tenant: reach.tenant.clone(),
            wait: reach.timeout,
        })
    }

    /// Whether the connection has ended (the server went away): a new one is needed.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.client.ended().is_some()
    }

    /// The devices the registry knows, as it describes them.
    pub async fn list(&self) -> Result<Vec<Json>, String> {
        rpc::list_devices(&self.client, &self.tenant, self.wait)
            .await
            .map_err(|u| u.said(&self.tenant))
    }

    /// How the registry describes `device`: its functions with their labels, its events, its identity and status.
    /// `None` when the registry does not know it, or no registry answers (devices may be reached without one).
    pub async fn describe(&self, device: &str) -> Result<Option<Json>, String> {
        match rpc::get_device(&self.client, &self.tenant, device, self.wait).await {
            Ok(found) => Ok(found),
            Err(rpc::Unlisted::NoRegistry) => Ok(None),
            Err(other) => Err(other.said(&self.tenant)),
        }
    }

    /// Call `function` on `device`, and give its result; what went wrong, said plainly, with whether the device may
    /// have acted on it.
    pub async fn call(
        &self,
        device: &str,
        function: &str,
        params: Map<String, Json>,
    ) -> Result<Json, CallFailed> {
        if !nats::proto::token_fits(device) {
            return Err(CallFailed {
                said: format!("{device:?} is not a device's id"),
                ended: CallEnd::NotSent,
            });
        }
        rpc::call(&self.client, &self.tenant, device, function, params, self.wait)
            .await
            .map_err(|failed| CallFailed {
                said: failed.said(device, &self.tenant),
                ended: CallEnd::of(&failed),
            })
    }
}

/// A call that gave no result: why, and how far it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFailed {
    /// What happened, for a person or a model.
    pub said: String,
    pub ended: CallEnd,
}

/// How far a failed call went: whether the device may have carried it out, so whether sending it again is safe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallEnd {
    /// It never reached a device: none listens by that id, or the id is not one.
    NotSent,
    /// The device refused it before acting: JSON-RPC's parse error, invalid request, unknown method or invalid
    /// parameters (-32700, -32600, -32601, -32602).
    Refused,
    /// The device may have carried it out, all or part: no answer in time, the connection lost once it was sent, an
    /// answer that is not JSON-RPC, or an error raised while it ran (Device Connect's -32000 among them).
    MayHaveActed,
}

impl CallEnd {
    pub(super) fn of(failed: &rpc::Failed) -> Self {
        match failed {
            rpc::Failed::NoDevice => Self::NotSent,
            rpc::Failed::Refused {
                code: -32700 | -32600 | -32601 | -32602,
                ..
            } => Self::Refused,
            rpc::Failed::Refused { .. }
            | rpc::Failed::Late(_)
            | rpc::Failed::Lost(_)
            | rpc::Failed::Garbled => Self::MayHaveActed,
        }
    }
}

/// The events a workflow's trigger hears, as they are sent, on a connection of their own.
#[derive(Debug)]
pub struct Events {
    client: Client,
    sids: Vec<u64>,
    inbox: mpsc::Receiver<Message>,
    tenant: String,
    wanted: Wanted,
    wait: Duration,
}

/// An event a device sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub device: String,
    /// The event's name, as the driver calls it (`temperature_alarm`).
    pub event: String,
    /// What the event carries: a notification's `params`, or what was sent as it came.
    pub value: Json,
}

impl Devices {
    /// The events of `devices` (by id, or the start of their id then `*`; none: every device) named in `events` (none:
    /// every event of the devices' own), from now on, on this connection. With a `group`, each event goes to one
    /// listener of those that name the same group (a NATS queue group), so the nodes of a cluster share them out.
    pub async fn events(
        self,
        devices: &[String],
        events: &[String],
        group: Option<&str>,
    ) -> Result<Events, String> {
        if let Some(g) = group.filter(|g| !nats::proto::token_fits(g)) {
            return Err(format!("{g:?} is not a queue group's name"));
        }
        let wanted = Wanted::read(devices, events, ("devices", "events"))?;
        let subjects = wanted.subjects(&self.tenant);
        let (sids, inbox) = subscribed(&self.client, &subjects, group, self.wait)
            .await
            .map_err(|(_, why)| why)?;
        Ok(Events {
            client: self.client,
            sids,
            inbox,
            tenant: self.tenant,
            wanted,
            wait: self.wait,
        })
    }
}

impl Events {
    /// Stop listening and lose nothing the server already sent: it is told to send no more, and `next` gives what had
    /// come before that, then `None`. In a group, the events after it go to the others.
    pub async fn stop(&mut self) {
        for sid in &self.sids {
            let _ = self.client.unsubscribe(*sid).await;
        }
        // The server answers a ping after all it sent before it: then every event before the end has come.
        let _ = self.client.flush(self.wait).await;
        for sid in self.sids.drain(..) {
            self.client.forget(sid);
        }
    }

    /// The next event; `None` once the connection has ended, or once it has been stopped and what had come is given.
    pub async fn next(&mut self) -> Option<Heard> {
        loop {
            let m = self.inbox.recv().await?;
            let Some((device, event, value)) = rpc::heard(&self.tenant, &m.subject, &m.payload) else {
                continue;
            };
            if !self.wanted.wanted(&device, &event) {
                continue;
            }
            let value = serde_json::from_slice(&value).unwrap_or(Json::Null);
            return Some(Heard { device, event, value });
        }
    }
}
