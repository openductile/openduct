// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What the `http` step does beyond one plain request: signing in with a kind of its own (a key in the query,
//! headers of one's own, HTTP digest, any OAuth 2.0 service, OAuth 1.0a) - an app's own credential is signed in as
//! the app's actions are, by `crate::app_files::sign_http` - tokens kept fresh, a list read page after page,
//! requests sent in batches, and a step's own way (its certificate unchecked, a proxy). The step's run is in
//! `crate::run` (`run/http.rs`); what is here is what it builds on, each part testable alone.

pub(crate) mod digest;
pub(crate) mod oauth1;
pub mod oauth2;
pub mod pages;
pub(crate) mod sign_ins;
pub(crate) mod tokens;
pub mod way;
