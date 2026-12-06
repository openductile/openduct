// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! How one HTTP step's requests go, when not as every other's: with the server's certificate unchecked
//! (`certificate: unchecked` - on purpose, for a device or a test server with a certificate of its own making), and
//! through a proxy (`proxy:`).
//!
//! The step's run says so for everything it sends (its token requests and next pages too); the run's effects read
//! it as they send ([`current`]) and send with a client made for that way, kept for the next request alike. The
//! guard against this machine's network still holds: a proxy on it is refused unless the installation allows it.

use std::future::Future;

/// A proxy a step's requests go through: its address, and who signs in to it.
#[derive(Clone, PartialEq, Eq)]
pub struct Proxy {
    pub url: String,
    /// The user name and password of the proxy's credential (a `basic` one).
    pub user: Option<(String, String)>,
}

impl std::fmt::Debug for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The password never shown.
        f.debug_struct("Proxy")
            .field("url", &self.url)
            .field("user", &self.user.as_ref().map(|(u, _)| u))
            .finish()
    }
}

/// How a step's requests go.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Way {
    /// The server's certificate taken without being checked.
    pub unchecked: bool,
    pub proxy: Option<Proxy>,
}

/// A step's `proxy:` setting: the address, and the name of the credential that signs in to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxySetting {
    pub url: String,
    pub credential: Option<String>,
}

tokio::task_local! {
    static WAY: Way;
}

/// Runs `work` with its requests going `way` (as every other's, with none).
pub(crate) async fn within<F: Future>(way: Option<Way>, work: F) -> F::Output {
    match way {
        Some(way) => WAY.scope(way, work).await,
        None => work.await,
    }
}

/// How the request being sent goes, when its step says.
#[must_use]
pub fn current() -> Option<Way> {
    WAY.try_with(Clone::clone).ok()
}

/// A step's `proxy:` read: an address of `http://` or `https://`, with no user in it (a credential holds that).
pub(crate) fn proxy_setting(url: &str, credential: Option<String>, at: &str) -> Result<ProxySetting, String> {
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| {
        format!("{at}: {url:?} is not an address - a proxy's address, as http://proxy.example.com:3128")
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none_or(str::is_empty) {
        return Err(format!(
            "{at}: a proxy's address, as http://proxy.example.com:3128"
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(format!(
            "{at}: no user name or password in the address - name a basic credential (proxy: {{url, credential}})"
        ));
    }
    Ok(ProxySetting {
        url: url.trim().to_owned(),
        credential,
    })
}

/// A client for requests that go `way`: as the run's own (`builder`), the certificate unchecked and the proxy as it
/// says. Refused: a proxy on this machine's network, unless `allow_private`.
pub(crate) fn client(
    way: &Way,
    builder: reqwest::ClientBuilder,
    allow_private: bool,
) -> Result<reqwest::Client, String> {
    let mut builder = builder.tls_danger_accept_invalid_certs(way.unchecked);
    if let Some(p) = &way.proxy {
        let url = reqwest::Url::parse(&p.url).map_err(|e| format!("the proxy {:?}: {e}", p.url))?;
        if let Some(why) = (!allow_private)
            .then(|| openduct_connect::reach::url_refused(&url, "workflows"))
            .flatten()
        {
            return Err(format!("the proxy: {why}"));
        }
        let mut proxy = reqwest::Proxy::all(url).map_err(|e| format!("the proxy {:?}: {e}", p.url))?;
        if let Some((user, password)) = &p.user {
            proxy = proxy.basic_auth(user, password);
        }
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| format!("cannot set up HTTP: {e}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_proxy_s_address_is_checked_and_holds_no_password() {
        let p = proxy_setting(" http://proxy.example.com:3128 ", Some("office".to_owned()), "p").unwrap();
        assert_eq!(p.url, "http://proxy.example.com:3128");
        for (url, said) in [
            ("proxy.example.com:3128", "a proxy's address"),
            ("socks5://proxy.example.com:1080", "a proxy's address"),
            ("not an address", "is not an address"),
            (
                "http://ann:made-up@proxy.example.com:3128",
                "name a basic credential",
            ),
        ] {
            let e = proxy_setting(url, None, "p").unwrap_err();
            assert!(e.contains(said), "{url}: {e}");
        }
        let shown = format!(
            "{:?}",
            Proxy {
                url: "http://proxy.example.com".to_owned(),
                user: Some(("ann".to_owned(), "made-up password".to_owned()))
            }
        );
        assert!(shown.contains("ann") && !shown.contains("made-up"), "{shown}");
    }

    #[test]
    fn a_proxy_on_this_machine_s_network_is_refused_unless_allowed() {
        let way = Way {
            unchecked: true,
            proxy: Some(Proxy {
                url: "http://127.0.0.1:3128".to_owned(),
                user: None,
            }),
        };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let e = client(&way, reqwest::Client::builder(), false).unwrap_err();
        assert!(e.contains("the proxy:"), "{e}");
        assert!(client(&way, reqwest::Client::builder(), true).is_ok());
    }

    #[tokio::test]
    async fn the_way_is_known_only_within_its_step() {
        assert_eq!(current(), None);
        let way = Way {
            unchecked: true,
            proxy: None,
        };
        let seen = within(Some(way.clone()), async { current() }).await;
        assert_eq!(seen, Some(way));
        assert_eq!(within(None, async { current() }).await, None);
        assert_eq!(current(), None);
    }
}
