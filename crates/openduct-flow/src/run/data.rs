// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The work of the data steps of [`crate::data`]: each reads what the run has, and what a test run says beside its
//! result (a stand-in key) is said in the step's record.

use openduct_expr::{Env, Record, Value};
use serde_json::{Map, Value as Json};

use super::{Done, Run, tree};
use crate::data::jwt::{self, JwtAction};
use crate::data::markdown;
use crate::data::{DataStep, JwtStep, MarkdownStep};

pub(super) async fn run(run: &Run<'_>, step: &DataStep, env: &Env<'_>) -> Result<Done, String> {
    let (result, note) = match step {
        DataStep::Jwt(j) => token(run, j, env)?,
        DataStep::Markdown(m) => (written(m, env)?, None),
        DataStep::Compare(c) => {
            let a = c.a.value(env).map_err(|e| format!("a: {e}"))?;
            let b = c.b.value(env).map_err(|e| format!("b: {e}"))?;
            (super::compare::compare(c, a, b)?, None)
        }
        DataStep::OnlyNew(o) => super::only_new::only_new(run, o, env).await?,
    };
    Ok(match note {
        None => Done::Value(result),
        Some(said) => {
            let mut note = Record::new();
            note.insert("note".to_owned(), Value::text(said));
            Done::Noted(result, Value::record(note))
        }
    })
}

/// A tree made into a JSON record, or why not.
fn record_of(t: Option<&crate::model::Tree>, env: &Env<'_>, what: &str) -> Result<Map<String, Json>, String> {
    let Some(t) = t else { return Ok(Map::new()) };
    match serde_json::from_str::<Json>(&tree(t, env).map_err(|e| format!("{what}: {e}"))?.to_json()) {
        Ok(Json::Object(m)) => Ok(m),
        Ok(Json::Null) => Ok(Map::new()),
        _ => Err(format!("{what}: a record of fields")),
    }
}

fn token(run: &Run<'_>, j: &JwtStep, env: &Env<'_>) -> Result<(Value, Option<String>), String> {
    let render = |t: Option<&crate::template::Template>, what: &str| {
        t.map(|t| t.render(env).map_err(|e| format!("{what}: {e}")))
            .transpose()
    };
    if j.action == JwtAction::Decode {
        return Ok((
            jwt::decode(&render(j.token.as_ref(), "token")?.unwrap_or_default())?,
            None,
        ));
    }
    let name = j.credential.as_deref().unwrap_or_default();
    let credential = run.effects.credential(name)?;
    if !matches!(credential.kind.as_str(), "jwt" | "test") {
        return Err(format!(
            "{name} is a {} credential: a jwt step takes a jwt one",
            credential.kind
        ));
    }
    match j.action {
        JwtAction::Sign => jwt::sign(
            &credential,
            j.algorithm,
            &record_of(j.header.as_ref(), env, "header")?,
            record_of(j.claims.as_ref(), env, "claims")?,
            j.expires_in,
        ),
        _ => {
            let expected = jwt::Expected {
                issuer: render(j.issuer.as_ref(), "issuer")?.filter(|i| !i.is_empty()),
                audience: render(j.audience.as_ref(), "audience")?.filter(|a| !a.is_empty()),
                leeway: j.leeway,
            };
            jwt::verify(
                &render(j.token.as_ref(), "token")?.unwrap_or_default(),
                &credential,
                j.algorithm,
                &expected,
            )
        }
    }
}

/// The text written as HTML or as Markdown; a blank stays blank.
fn written(m: &MarkdownStep, env: &Env<'_>) -> Result<Value, String> {
    let given = m.text.value(env).map_err(|e| format!("text: {e}"))?;
    if given.is_null() {
        return Ok(Value::Null);
    }
    let text = crate::template::as_text(&given);
    let out = if m.to_html {
        markdown::to_html(&text, m.raw_html)?
    } else {
        markdown::to_markdown(&text)?
    };
    Ok(Value::text(out))
}
