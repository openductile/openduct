// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a `browser` step (see [`crate::browser`]): its settings are that module's to check, with this workflow's
//! templates.

use serde_json::Value as Json;

use super::{Kind, Reader};

impl Reader {
    pub(super) fn browser(&self, body: &Json, at: &str) -> Result<Kind, String> {
        let step = crate::browser::settings::parse(body, at, &|v, a| self.template(v, a))?;
        Ok(Kind::Browser(Box::new(step)))
    }
}
