// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A command run on a server over the SSH client of [`super::ssh`], for the `ssh` step: the address guarded as every
//! server's is, the server's host key required - the one the credential holds, or, only where the installation's
//! admin allows it, the one seen the first time, kept from then on - and a sign-in by key or password.

use std::collections::BTreeMap;
use std::time::Duration;

use super::keys::{Pin, UserKey};
use super::ssh;
use crate::apps::Credential;
use crate::run::Effects;

pub(crate) use super::ssh::exec::Ran;

fn field(c: &Credential, name: &str) -> Option<String> {
    c.fields
        .get(name)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// The server a credential names.
pub(crate) fn host(c: &Credential, name: &str) -> Result<String, String> {
    if !matches!(c.kind.as_str(), "ssh" | "sftp") {
        return Err(format!(
            "{name} is a {} credential: an ssh step takes an ssh (or sftp) one",
            c.kind
        ));
    }
    field(c, "host").ok_or_else(|| format!("the credential {name} has no host"))
}

/// What is run, and its limits.
#[derive(Debug)]
pub(crate) struct Asked<'a> {
    /// The line the server's shell reads.
    pub line: &'a str,
    pub input: &'a [u8],
    /// The most of each output kept, in bytes.
    pub most: usize,
    pub time: Duration,
    pub allow_private: bool,
    /// Whether a host key seen the first time is kept (the admin's choice); otherwise the credential must hold it.
    pub trust_first_use: bool,
}

/// Connects, checks the server's key, signs in, runs the line, and says goodbye.
pub(crate) async fn run(
    effects: &dyn Effects,
    name: &str,
    c: &Credential,
    asked: Asked<'_>,
) -> Result<Ran, String> {
    let host = host(c, name)?;
    let port = match field(c, "port") {
        Some(p) => p
            .parse::<u16>()
            .map_err(|_| format!("port: {p:?} is not a port"))?,
        None => 22,
    };
    let user = field(c, "username").ok_or_else(|| format!("the credential {name} has no username"))?;
    let pin = field(c, "host_key").map(|k| Pin::parse(&k)).transpose()?;
    if pin.is_none() && !asked.trust_first_use {
        return Err(format!(
            "the credential {name} holds no host_key for {host}: put the server's key in it (as ssh-keyscan prints \
             it, or its SHA256: fingerprint) - or the installation's admin starts OpenDuct with \
             --ssh-trust-first-use, and the key seen the first time is kept"
        ));
    }
    let key = c
        .fields
        .get("private_key")
        .filter(|k| !k.trim().is_empty())
        .map(|k| UserKey::parse(k))
        .transpose()?;
    let password = c.fields.get("password").filter(|p| !p.is_empty()).cloned();
    let work = async {
        let (stream, _) = super::super::net::connect(&host, port, asked.allow_private).await?;
        let mut transport = ssh::Transport::start(stream, &host, pin.clone()).await?;
        transport
            .sign_in(&user, key.as_ref(), password.as_deref())
            .await
            .map_err(|e| e.replace("the sftp credential", "the credential"))?;
        if pin.is_none() {
            // The first time, where the admin allows it: kept, and every connection after this one must see it.
            let recorded = Pin::recorded(&transport.host_key)?;
            effects
                .keep_credential(name, BTreeMap::from([("host_key".to_owned(), recorded)]))
                .await
                .map_err(|e| format!("{host}'s host key could not be kept in {name} for next time: {e}"))?;
        }
        let ran = transport
            .exec(asked.line, asked.input, asked.most, asked.time)
            .await;
        transport.close().await;
        ran
    };
    match tokio::time::timeout(asked.time, work).await {
        Ok(done) => done,
        Err(_) => Err(format!(
            "it ran for more than {}s on {host}: OpenDuct closed the connection (whether the server then stops the \
             command is the server's to say)",
            asked.time.as_secs()
        )),
    }
}
