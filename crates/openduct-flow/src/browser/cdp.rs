// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A session with the browser over the Chrome DevTools Protocol: a profile of its own (a browser context, gone when
//! the session ends), one page in it, commands sent and their answers waited for while the browser's own events are
//! dealt with - above all every request the page makes, which is held until this side says it may go
//! ([`Guard`]). Every wait ends at the step's time.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};

use super::socket::{Address, Socket, get};

/// The most requests one session's pages make: a page that never stops asking is stopped.
const MAX_REQUESTS: usize = 5_000;
/// How long a name may take to be looked up.
const LOOKUP_TIME: Duration = Duration::from_secs(5);

/// The host of an address: its name or number, in small letters, without port or brackets.
pub(crate) fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next()?
    } else {
        authority.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn scheme_of(url: &str) -> &str {
    url.split(':').next().unwrap_or_default()
}

/// What decides whether a request may go: only the web's own addresses unless the installation allows its own
/// network, only http and https (and what a page holds in itself), and - for a page opened, when the step names
/// hosts - only those hosts.
#[derive(Debug)]
pub(crate) struct Guard {
    pub allow_private: bool,
    /// The hosts pages may be opened on (each, and the names under it); none: any.
    pub hosts: Option<Vec<String>>,
    known: HashMap<String, bool>,
}

impl Guard {
    pub(crate) fn new(allow_private: bool, hosts: Option<Vec<String>>) -> Self {
        Self {
            allow_private,
            hosts,
            known: HashMap::new(),
        }
    }

    fn named(&self, host: &str) -> bool {
        self.hosts.as_ref().is_none_or(|hosts| {
            hosts
                .iter()
                .any(|h| host == h || host.ends_with(&format!(".{h}")))
        })
    }

    /// Whether `url` may be asked for; `page`: it is a page being opened, not something a page loads.
    pub(crate) async fn allows(&mut self, url: &str, page: bool) -> Result<(), String> {
        let shown: String = url.chars().take(200).collect();
        match scheme_of(url) {
            "http" | "https" | "ws" | "wss" => {}
            "about" | "data" | "blob" if !page || url == "about:blank" => return Ok(()),
            other => {
                return Err(format!("{shown}: a page is opened by http or https, not {other}"));
            }
        }
        let host = host_of(url).ok_or_else(|| format!("{shown}: not an address"))?;
        if page && !self.named(&host) {
            return Err(format!(
                "{host} is not one of the hosts this browser may open ({})",
                self.hosts.as_deref().unwrap_or_default().join(", ")
            ));
        }
        if self.allow_private {
            return Ok(());
        }
        let private = match self.known.get(&host) {
            Some(known) => *known,
            None => {
                let private = match host.parse::<IpAddr>() {
                    Ok(ip) => crate::private(ip),
                    Err(_) => {
                        let found =
                            tokio::time::timeout(LOOKUP_TIME, tokio::net::lookup_host((host.as_str(), 80)))
                                .await;
                        match found {
                            Ok(Ok(addresses)) => {
                                let all: Vec<_> = addresses.collect();
                                all.is_empty() || all.iter().any(|a| crate::private(a.ip()))
                            }
                            // A name that cannot be found is not let through to be found differently by the browser.
                            _ => true,
                        }
                    }
                };
                if self.known.len() < 2_000 {
                    self.known.insert(host.clone(), private);
                }
                private
            }
        };
        if private {
            return Err(format!(
                "{host} is on a private network (or cannot be found): start OpenDuct with --allow-private-network to \
                 let the browser step open it"
            ));
        }
        Ok(())
    }
}

/// A session: the connection, its page, and what the page did meanwhile.
#[derive(Debug)]
pub(crate) struct Cdp {
    socket: Socket,
    next_id: u64,
    session: Option<String>,
    context: Option<String>,
    pub guard: Guard,
    /// When the step's time is over.
    pub until: Instant,
    /// Why the step cannot go on (a page on a private network, too many pages), once that is so.
    refused: Option<String>,
    /// Pages opened so far, and the most allowed.
    pub pages: usize,
    pub max_pages: usize,
    requests: usize,
    /// Requests of the page's that were not let through.
    pub blocked: usize,
    /// What the page's dialogs said (each dismissed).
    pub dialogs: Vec<String>,
}

impl Cdp {
    /// Connects to the browser at `address`, makes a profile of its own and a page in it.
    pub(crate) async fn open(
        address: &Address,
        guard: Guard,
        until: Instant,
        max_pages: usize,
        (width, height): (u32, u32),
    ) -> Result<Self, String> {
        let mut address = address.clone();
        if address.path == "/" {
            // The admin gave the browser, not a connection: the browser says where its connection is.
            let said = get(&address, "/json/version").await?;
            let said: Json = serde_json::from_slice(&said)
                .map_err(|_| format!("the browser at {} did not describe itself", address.shown()))?;
            let url = said
                .get("webSocketDebuggerUrl")
                .and_then(Json::as_str)
                .ok_or_else(|| format!("the browser at {} gave no DevTools connection", address.shown()))?;
            let path = url
                .split_once("://")
                .and_then(|(_, rest)| rest.find('/').map(|i| rest.get(i..).unwrap_or("/")))
                .unwrap_or("/");
            address.path = path.to_owned();
        }
        let socket = match tokio::time::timeout_at(until.into(), Socket::connect(&address)).await {
            Ok(connected) => connected?,
            Err(_) => return Err("the browser step's time ran out".to_owned()),
        };
        let mut cdp = Self {
            socket,
            next_id: 0,
            session: None,
            context: None,
            guard,
            until,
            refused: None,
            pages: 0,
            max_pages,
            requests: 0,
            blocked: 0,
            dialogs: Vec::new(),
        };
        let context = cdp
            .call("Target.createBrowserContext", json!({ "disposeOnDetach": true }))
            .await?;
        let context = text(&context, "browserContextId")?;
        cdp.context = Some(context.clone());
        let target = cdp
            .call(
                "Target.createTarget",
                json!({ "url": "about:blank", "browserContextId": context }),
            )
            .await?;
        let attached = cdp
            .call(
                "Target.attachToTarget",
                json!({ "targetId": text(&target, "targetId")?, "flatten": true }),
            )
            .await?;
        cdp.session = Some(text(&attached, "sessionId")?);
        cdp.call("Page.enable", json!({})).await?;
        cdp.call("Network.enable", json!({})).await?;
        cdp.call("Fetch.enable", json!({ "patterns": [{ "urlPattern": "*" }] }))
            .await?;
        cdp.call(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false }),
        )
        .await?;
        Ok(cdp)
    }

    async fn send(&mut self, method: &str, params: Json) -> Result<u64, String> {
        self.next_id += 1;
        let mut message = json!({ "id": self.next_id, "method": method, "params": params });
        // The browser's own commands (its targets) go to the browser; every other to the page.
        if let (Some(session), false) = (&self.session, method.starts_with("Target."))
            && let Some(fields) = message.as_object_mut()
        {
            fields.insert("sessionId".to_owned(), json!(session));
        }
        self.socket.send(&message.to_string()).await?;
        Ok(self.next_id)
    }

    async fn incoming(&mut self) -> Result<Json, String> {
        match tokio::time::timeout_at(self.until.into(), self.socket.next()).await {
            Ok(message) => serde_json::from_str(&message?)
                .map_err(|_| "the browser sent what is not a DevTools message".to_owned()),
            Err(_) => Err("the browser step's time ran out".to_owned()),
        }
    }

    /// Sends a command and waits for its answer, dealing with what the browser says meanwhile.
    pub(crate) async fn call(&mut self, method: &str, params: Json) -> Result<Json, String> {
        if let Some(why) = &self.refused {
            return Err(why.clone());
        }
        let id = self.send(method, params).await?;
        loop {
            let message = self.incoming().await?;
            if message.get("id").and_then(Json::as_u64) == Some(id) {
                if let Some(why) = &self.refused {
                    return Err(why.clone());
                }
                if let Some(error) = message.get("error") {
                    let said: String = error
                        .get("message")
                        .and_then(Json::as_str)
                        .unwrap_or("an error")
                        .chars()
                        .take(300)
                        .collect();
                    return Err(format!("the browser could not do {method}: {said}"));
                }
                return Ok(message.get("result").cloned().unwrap_or(Json::Null));
            }
            self.event(&message).await?;
        }
    }

    /// Deals with what the browser says for `wait`, with no command of this side's waited for.
    pub(crate) async fn idle(&mut self, wait: Duration) -> Result<(), String> {
        let until = (Instant::now() + wait).min(self.until);
        while let Ok(message) = tokio::time::timeout_at(until.into(), self.socket.next()).await {
            let message: Json = serde_json::from_str(&message?).unwrap_or(Json::Null);
            self.event(&message).await?;
        }
        match &self.refused {
            Some(why) => Err(why.clone()),
            None => Ok(()),
        }
    }

    /// One event of the browser's.
    async fn event(&mut self, message: &Json) -> Result<(), String> {
        let params = message.get("params").unwrap_or(&Json::Null);
        match message.get("method").and_then(Json::as_str) {
            Some("Fetch.requestPaused") => {
                let id = params.get("requestId").cloned().unwrap_or(Json::Null);
                let url = params
                    .pointer("/request/url")
                    .and_then(Json::as_str)
                    .unwrap_or_default();
                let page = params.get("resourceType").and_then(Json::as_str) == Some("Document")
                    && params.get("frameId").is_some()
                    && params
                        .pointer("/request/headers/Sec-Fetch-Dest")
                        .and_then(Json::as_str)
                        != Some("iframe");
                self.requests += 1;
                let allowed = if self.requests > MAX_REQUESTS {
                    Err(format!("the page made more than {MAX_REQUESTS} requests"))
                } else {
                    self.guard.allows(url, page).await
                };
                match allowed {
                    Ok(()) => {
                        self.send("Fetch.continueRequest", json!({ "requestId": id }))
                            .await?;
                    }
                    Err(why) => {
                        self.blocked += 1;
                        if page || self.requests > MAX_REQUESTS {
                            self.refused.get_or_insert(why);
                        }
                        self.send(
                            "Fetch.failRequest",
                            json!({ "requestId": id, "errorReason": "BlockedByClient" }),
                        )
                        .await?;
                    }
                }
            }
            Some("Network.responseReceived") => {
                // Where the page's own answer came from, as the browser saw it: a name may lead the browser
                // somewhere it did not lead this side.
                let from = params
                    .pointer("/response/remoteIPAddress")
                    .and_then(Json::as_str)
                    .map(|a| a.trim_start_matches('[').trim_end_matches(']'))
                    .and_then(|a| a.parse::<IpAddr>().ok());
                if params.get("type").and_then(Json::as_str) == Some("Document")
                    && !self.guard.allow_private
                    && from.is_some_and(crate::private)
                {
                    let url: String = params
                        .pointer("/response/url")
                        .and_then(Json::as_str)
                        .unwrap_or_default()
                        .chars()
                        .take(200)
                        .collect();
                    self.refused.get_or_insert(format!(
                        "{url} was answered from a private network, and is refused (--allow-private-network lets \
                         the browser step open it)"
                    ));
                }
            }
            Some("Page.frameNavigated") if params.pointer("/frame/parentId").is_none() => {
                let url = params
                    .pointer("/frame/url")
                    .and_then(Json::as_str)
                    .unwrap_or_default();
                if url != "about:blank" {
                    self.pages += 1;
                    if self.pages > self.max_pages {
                        self.refused
                            .get_or_insert(format!("more than {} pages were opened", self.max_pages));
                    }
                    if let Err(why) = self.guard.allows(url, true).await {
                        self.refused.get_or_insert(why);
                    }
                }
            }
            Some("Page.javascriptDialogOpening") => {
                if self.dialogs.len() < 20 {
                    let said: String = params
                        .get("message")
                        .and_then(Json::as_str)
                        .unwrap_or_default()
                        .chars()
                        .take(300)
                        .collect();
                    self.dialogs.push(said);
                }
                self.send("Page.handleJavaScriptDialog", json!({ "accept": false }))
                    .await?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Whether the session can go on: nothing refused, and time left.
    pub(crate) fn usable(&self) -> bool {
        self.refused.is_none() && Instant::now() < self.until
    }

    /// Ends the session: its profile is thrown away, and the connection closed.
    pub(crate) async fn close(mut self) {
        self.refused = None;
        self.until = Instant::now() + Duration::from_secs(3);
        if let Some(context) = self.context.take() {
            let _ = self
                .call(
                    "Target.disposeBrowserContext",
                    json!({ "browserContextId": context }),
                )
                .await;
        }
        self.socket.close().await;
    }
}

fn text(from: &Json, name: &str) -> Result<String, String> {
    from.get(name)
        .and_then(Json::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("the browser's answer has no {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_read_out_of_an_address() {
        assert_eq!(
            host_of("https://Example.com:8443/a?b#c").as_deref(),
            Some("example.com")
        );
        assert_eq!(host_of("http://user:pw@10.0.0.1/x").as_deref(), Some("10.0.0.1"));
        assert_eq!(host_of("http://[::1]:9/").as_deref(), Some("::1"));
        assert_eq!(
            host_of("http://a.example@evil.example/").as_deref(),
            Some("evil.example")
        );
        assert_eq!(host_of("about:blank"), None);
    }

    #[tokio::test]
    async fn only_the_webs_own_addresses_and_the_hosts_named_are_let_through() {
        let mut guard = Guard::new(false, None);
        for refused in [
            "http://127.0.0.1/",
            "http://localhost:5480/api",
            "http://169.254.169.254/latest/meta-data",
            "http://[::1]/",
            "http://10.1.2.3/",
            "file:///etc/passwd",
            "chrome://settings",
            "javascript:alert(1)",
        ] {
            assert!(guard.allows(refused, true).await.is_err(), "{refused}");
        }
        assert!(guard.allows("data:text/html,hi", false).await.is_ok());
        assert!(guard.allows("data:text/html,hi", true).await.is_err());
        assert!(guard.allows("about:blank", true).await.is_ok());
        assert!(guard.allows("https://93.184.215.14/", true).await.is_ok());
        let mut open = Guard::new(true, Some(vec!["portal.example.com".to_owned()]));
        assert!(open.allows("http://127.0.0.1/", false).await.is_ok());
        assert!(open.allows("https://portal.example.com/a", true).await.is_ok());
        assert!(open.allows("https://eu.portal.example.com/a", true).await.is_ok());
        assert!(
            open.allows("https://evilportal.example.com/", true)
                .await
                .is_err()
        );
        assert!(open.allows("https://cdn.example.net/app.js", false).await.is_ok());
    }
}
