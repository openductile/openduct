// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a `command` or an `ssh` step (see [`crate::shell`]): its settings are that module's to check, with this
//! workflow's templates and expressions.

use serde_json::Value as Json;

use super::{Kind, Reader};

impl Reader {
    pub(super) fn shell(&self, kind: &str, body: &Json, at: &str) -> Result<Kind, String> {
        let template = |v: &Json, a: &str| self.template(v, a);
        let expression = |v: &Json, a: &str| self.expression(v, a);
        let step = if kind == "ssh" {
            crate::shell::settings::ssh(body, at, &template, &expression)?
        } else {
            crate::shell::settings::command(body, at, &template, &expression)?
        };
        Ok(Kind::Shell(step))
    }
}
