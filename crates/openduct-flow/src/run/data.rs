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
        DataStep::Compare(c) => match (&c.last_time, &c.b) {
            (Some(last), _) => super::compare::against_last_time(run, c, last, env).await?,
            (None, Some(b)) => {
                let a = c.a.value(env).map_err(|e| format!("a: {e}"))?;
                let b = b.value(env).map_err(|e| format!("b: {e}"))?;
                (super::compare::compare(c, a, b)?, None)
            }
            (None, None) => return Err("b: the list to compare with".to_owned()),
        },
        DataStep::OnlyNew(o) => super::only_new::only_new(run, o, env).await?,
        DataStep::Match(m) => (super::matching::matched(m, env)?, None),
        DataStep::InvoiceCheck(i) => (invoice_checked(i, env)?, None),
        DataStep::Price(p) => super::price::priced(run, p, env).await?,
        DataStep::EmailCheck(e) => {
            let addresses = tree(&e.addresses, env).map_err(|e| format!("addresses: {e}"))?;
            let checked = crate::data::email_check::check(run.effects, &addresses, e.mail_servers).await?;
            (checked, None)
        }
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

/// An `invoice_check` step: what it is given worked out, then the rules of [`crate::data::invoice_check`].
fn invoice_checked(
    step: &crate::data::invoice_check::InvoiceCheckStep,
    env: &Env<'_>,
) -> Result<Value, String> {
    use crate::data::invoice_check::{Given, check};
    let json = |t: Option<&crate::model::Tree>, what: &str| -> Result<Json, String> {
        let Some(t) = t else { return Ok(Json::Null) };
        let value = tree(t, env).map_err(|e| format!("{what}: {e}"))?;
        serde_json::from_str(&value.to_json()).map_err(|e| format!("{what}: {e}"))
    };
    let names = |v: Json| -> Vec<String> {
        match v {
            Json::Array(all) => all.iter().filter_map(|n| n.as_str().map(str::to_owned)).collect(),
            Json::String(one) => vec![one],
            _ => Vec::new(),
        }
    };
    let invoice = json(Some(&step.invoice), "invoice")?;
    let text = match &step.text {
        Some(t) => Some(t.render(env).map_err(|e| format!("text: {e}"))?).filter(|t| !t.trim().is_empty()),
        None => None,
    };
    let sources = json(step.sources.as_ref(), "sources")?;
    let calculated = names(json(step.calculated.as_ref(), "calculated")?);
    let own_companies = names(json(step.own_companies.as_ref(), "own_companies")?);
    let supplier_currencies = json(step.supplier_currencies.as_ref(), "supplier_currencies")?;
    let mut out = check(&Given {
        invoice: &invoice,
        text: text.as_deref(),
        sources: &sources,
        calculated: &calculated,
        own_companies: &own_companies,
        supplier_currencies: &supplier_currencies,
        date_order: step.date_order.as_deref(),
        rounding: step.rounding,
        tolerance: step.tolerance,
    })?;
    // The file's own hash: the same PDF twice is the same invoice, however a model read it the second time.
    let file = json(step.file.as_ref(), "file")?;
    if let Some(fields) = out.as_object_mut() {
        let hash = file
            .get("file")
            .and_then(Json::as_str)
            .and_then(crate::files::parse_reference)
            .map(|(_, sha256)| sha256);
        if step.file.is_some() && hash.is_none() {
            return Err("file: a file of the run, as {{ steps.pdf }}".to_owned());
        }
        fields.insert("file_hash".to_owned(), hash.map_or(Json::Null, Json::String));
    }
    Ok(Value::from_json(&out))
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
