// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A webhook's repeats taken as one (`idempotency:` on the webhook trigger, "Treat repeats as one" in the studio):
//! each call's key, worked out from the call - a header, or a sender's own event id in its body - and how long a key
//! is kept. A call whose key was seen within that time starts no run: its caller is given the first call's answer
//! again. The studio does the rest (see the studio's `hook_repeats`); here the setting is read and checked.
//!
//! ```yaml
//! trigger:
//!   webhook:
//!     token: a-long-token-of-its-own
//!     idempotency: { key: '{{ trigger.headers["idempotency-key"] }}', keep: 24h }
//! ```

use std::time::Duration;

use serde_json::Value as Json;

use super::{Trigger, duration, text};
use crate::template::Template;

/// How long a key is kept unless the setting says.
pub(crate) const KEEP: Duration = Duration::from_secs(24 * 3600);
/// The shortest and longest a key may be kept.
pub(crate) const MIN_KEEP: Duration = Duration::from_secs(60);
pub(crate) const MAX_KEEP: Duration = Duration::from_secs(7 * 86_400);
/// The most characters a key has: a longer one is refused.
pub const MAX_KEY_CHARS: usize = 255;

/// The names a key may read: the call alone.
const READS: &str = "value (its body) and trigger (its headers, query and path)";

/// What a repeat of a call whose run failed is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AfterFailure {
    /// The failed run's answer again (`500`): nothing runs a second time. The failed record waits in CatchErr, to be
    /// run again from the step it failed at once the cause is fixed.
    #[default]
    Answer,
    /// The failed run, run again from the step it failed at - the steps that had ended taken from its history, the
    /// failed step's requests carrying the same keys - as Run again in CatchErr does.
    RunAgain,
}

impl AfterFailure {
    pub fn word(self) -> &'static str {
        match self {
            Self::Answer => "answer",
            Self::RunAgain => "run_again",
        }
    }
}

/// The formula a call's key is worked out by: compared by what is written.
#[derive(Debug, Clone)]
pub struct KeyFormula {
    source: String,
    template: Template,
}

impl PartialEq for KeyFormula {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl Eq for KeyFormula {}

impl KeyFormula {
    /// The formula as written.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The compiled formula.
    pub fn template(&self) -> &Template {
        &self.template
    }
}

/// A webhook's `idempotency:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Idempotency {
    pub key: KeyFormula,
    /// How long a key is kept: [`KEEP`] unless it says, [`MIN_KEEP`] to [`MAX_KEEP`].
    pub keep: Duration,
    /// A call with no key is refused (`400`); with `required: false`, it runs as any call does.
    pub required: bool,
    /// What a repeat of a call whose run failed is given.
    pub failed: AfterFailure,
}

const SAID: &str = "webhook.idempotency: { key: '{{ trigger.headers[\"idempotency-key\"] }}', keep: 24h } - \
                    a formula over the call that gives each call its key, and how long a key is kept";

/// `idempotency:` as written: none when absent. Its key is compiled once the file's format is known ([`compile`]).
pub(super) fn read(value: Option<&Json>) -> Result<Option<Idempotency>, String> {
    let settings = match value {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::Object(s)) => s,
        Some(_) => return Err(SAID.to_owned()),
    };
    if let Some(k) = settings
        .keys()
        .find(|k| !["key", "keep", "required", "failed"].contains(&k.as_str()))
    {
        return Err(format!(
            "webhook.idempotency.{k}: not a setting (key, keep, required, failed)"
        ));
    }
    let source = text(settings.get("key"))
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| SAID.to_owned())?;
    if !crate::template::is_worked_out(source) {
        return Err(format!(
            "webhook.idempotency.key: a formula in {{{{ }}}} that reads the call - {READS} - as \
             {{{{ trigger.headers[\"idempotency-key\"] }}}} or {{{{ value.id }}}}; text as written would give every \
             call the same key"
        ));
    }
    let keep = match text(settings.get("keep")) {
        None => KEEP,
        Some(t) => duration(t)
            .filter(|d| (MIN_KEEP..=MAX_KEEP).contains(d))
            .ok_or("webhook.idempotency.keep: how long a key is kept, as 24h or 3d: 1m to 7d")?,
    };
    let required = match settings.get("required") {
        None | Some(Json::Null) => true,
        Some(Json::Bool(b)) => *b,
        Some(_) => {
            return Err(
                "webhook.idempotency.required: true (a call with no key is refused) or false (it runs as any call)"
                    .to_owned(),
            );
        }
    };
    let failed = match text(settings.get("failed")).map(str::trim) {
        None | Some("answer") => AfterFailure::Answer,
        Some("run_again") => AfterFailure::RunAgain,
        Some(other) => {
            return Err(format!(
                "webhook.idempotency.failed: answer (a repeat of a failed run's call gets its answer again) or \
                 run_again (it runs the failed run again from the step it failed at), not {other:?}"
            ));
        }
    };
    Ok(Some(Idempotency {
        key: KeyFormula {
            source: source.to_owned(),
            // Compiled with the rest of the file ([`compile`]): until then, no key.
            template: Template::text(""),
        },
        keep,
        required,
        failed,
    }))
}

/// The key's formula compiled as the file's other fields are (`template` reads one), and checked to read the call
/// alone.
pub(super) fn compile(
    trigger: &mut Trigger,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
) -> Result<(), String> {
    let Trigger::Webhook {
        idempotency: Some(idempotency),
        ..
    } = trigger
    else {
        return Ok(());
    };
    let at = "trigger: webhook.idempotency.key";
    let compiled = template(&Json::String(idempotency.key.source.clone()), at)?;
    if let Some(name) = compiled.names().into_iter().find(|n| {
        matches!(
            n.as_str(),
            "steps" | "vars" | "links" | "state" | "item" | "index"
        )
    }) {
        return Err(format!(
            "{at}: worked out from the call before anything runs - {READS} - not {name}"
        ));
    }
    idempotency.key.template = compiled;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use openduct_expr::{Env, Value};
    use serde_json::json;

    use super::*;
    use crate::Workflow;

    fn workflow(idempotency: &str, format: &str) -> Result<Workflow, String> {
        Workflow::parse(&format!(
            "name: Pay\n{format}trigger:\n  webhook:\n    idempotency: {idempotency}\nsteps:\n  - set: {{ a: '1' }}\n"
        ))
    }

    fn setting(w: &Workflow) -> &Idempotency {
        match &w.triggers[0].trigger {
            Trigger::Webhook {
                idempotency: Some(i), ..
            } => i,
            other => panic!("not a webhook with idempotency: {other:?}"),
        }
    }

    /// The key a call gives, as a run would see it: `value` its body, `trigger` its details.
    fn key_of(w: &Workflow, body: &Json, details: &Json) -> Result<Value, String> {
        let names = vec![("trigger".to_owned(), Value::from_json(details))];
        let value = Value::from_json(body);
        let env = Env {
            value: &value,
            message: &Value::Null,
            names: &names,
        };
        setting(w).key.template().value(&env)
    }

    #[test]
    fn a_key_is_read_from_a_header_or_the_body_with_sensible_defaults() {
        for format in ["", "format: 2\n"] {
            let w = workflow("{ key: '{{ trigger.headers[\"idempotency-key\"] }}' }", format).unwrap();
            let i = setting(&w);
            assert_eq!((i.keep, i.required, i.failed), (KEEP, true, AfterFailure::Answer));
            let details = json!({ "headers": { "idempotency-key": "k-1" } });
            assert_eq!(
                key_of(&w, &json!({}), &details).unwrap().to_json(),
                r#""k-1""#,
                "{format}"
            );
            let by_id = workflow(
                "{ key: '{{ value.id }}', keep: 3d, required: false, failed: run_again }",
                format,
            )
            .unwrap();
            let i = setting(&by_id);
            assert_eq!(
                (i.keep, i.required, i.failed),
                (Duration::from_secs(3 * 86_400), false, AfterFailure::RunAgain)
            );
            assert_eq!(
                key_of(&by_id, &json!({ "id": "evt_1" }), &json!({}))
                    .unwrap()
                    .to_json(),
                r#""evt_1""#
            );
        }
    }

    #[test]
    fn a_setting_that_cannot_work_is_refused_saying_why() {
        for (written, said) in [
            ("{ key: 'same-for-all' }", "every call the same key"),
            ("{ keep: 24h }", "a formula over the call"),
            ("{ key: '{{ value.id }}', keep: 10d }", "1m to 7d"),
            ("{ key: '{{ value.id }}', keep: 10s }", "1m to 7d"),
            ("{ key: '{{ value.id }}', required: 'yes' }", "required: true"),
            ("{ key: '{{ value.id }}', failed: retry }", "not \"retry\""),
            (
                "{ key: '{{ value.id }}', within: 2m }",
                "idempotency.within: not a setting",
            ),
            ("'{{ value.id }}'", "a formula over the call"),
            ("{ key: '{{ steps.a.id }}' }", "not steps"),
        ] {
            let e = workflow(written, "").unwrap_err();
            assert!(e.contains(said), "{written}: {e}");
        }
    }

    #[test]
    fn a_streamed_answer_is_never_given_again() {
        let e = Workflow::parse(
            "name: Ask\ntrigger:\n  webhook:\n    stream: answer\n    idempotency: { key: '{{ value.id }}' }\n\
             steps:\n  - name: answer\n    ai: { credential: model, prompt: \"{{ value.q }}\" }\n",
        )
        .unwrap_err();
        assert!(e.contains("a streamed answer is not given again"), "{e}");
    }
}
