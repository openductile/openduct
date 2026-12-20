// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A model-swap check: a workflow's kept cases run once for each of several models, its AI steps asking that model,
//! and for each model how many cases passed, the goal's measure, the tokens in and out and the time. What a case
//! expects and its checks are comparisons in code ([`super::checks`]); no model grades another's answer, and
//! nothing here says which model is better - the numbers are set side by side for a person to read.
//!
//! Two ways to run it. **On recorded answers** (the default): nothing is sent and no model is asked; each AI step
//! gives the answer the case holds for it - for that model when the case has one (`models:`), else for any
//! (`answers:`) - so the check itself can be tried, and a recorded comparison repeated, with no model at hand.
//! **Asking for real**: only when asked for, with the models' credentials. Then the AI steps' requests - and
//! nothing else - go out, masked as every request to a model is; every other step still answers with its stand-in.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use openduct_expr::Value;
use rust_decimal::Decimal;
use serde_json::Value as Json;

use super::{Answers, Case, CaseRun, Stand};
use crate::apps::Credential;
use crate::model::{Kind, Workflow};
use crate::run::{DryRun, Effects, Event, HttpRequest};

/// The step kinds that ask a model for an answer.
const AI_KINDS: &[&str] = &[
    "ai",
    "classify",
    "sentiment",
    "extract",
    "summarise",
    "agent",
    "intake",
];
/// Characters to a token, for an estimate before anything is asked.
const CHARS_A_TOKEN: usize = 4;

/// A model to try: its name as the service knows it, and the credential its requests use when not the steps' own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub model: String,
    pub credential: Option<String>,
}

impl Choice {
    /// Reads `small-1` or `small-1@other-credential`.
    pub fn read(text: &str) -> Result<Self, String> {
        let (model, credential) = match text.trim().split_once('@') {
            Some((model, credential)) => (model.trim(), Some(credential.trim())),
            None => (text.trim(), None),
        };
        if model.is_empty() || credential.is_some_and(str::is_empty) {
            return Err(format!(
                "{text:?}: a model's name, as the service knows it - or name@credential for one at another service"
            ));
        }
        Ok(Self {
            model: model.to_owned(),
            credential: credential.map(str::to_owned),
        })
    }

    /// As it is shown.
    pub fn name(&self) -> String {
        match &self.credential {
            Some(c) => format!("{}@{c}", self.model),
            None => self.model.clone(),
        }
    }
}

/// `definition` with every AI step asking `choice`: its `model` set, its `credential` when the choice names one,
/// and no fallback model - a check of one model must not be answered by another.
pub fn with_model(definition: &Json, choice: &Choice) -> Json {
    fn swap(value: &mut Json, choice: &Choice, depth: usize) {
        if depth > 64 {
            return;
        }
        match value {
            Json::Array(items) => items.iter_mut().for_each(|v| swap(v, choice, depth + 1)),
            Json::Object(fields) => {
                for (key, inner) in fields.iter_mut() {
                    if AI_KINDS.contains(&key.as_str())
                        && let Some(step) = inner.as_object_mut()
                        && step.contains_key("credential")
                    {
                        step.insert("model".to_owned(), Json::String(choice.model.clone()));
                        step.remove("fallback");
                        if let Some(credential) = &choice.credential {
                            step.insert("credential".to_owned(), Json::String(credential.clone()));
                        }
                    }
                    swap(inner, choice, depth + 1);
                }
            }
            _ => {}
        }
    }
    let mut swapped = definition.clone();
    if let Some(steps) = swapped.get_mut("steps") {
        swap(steps, choice, 0);
    }
    swapped
}

/// The names of the steps that ask a model, and the credentials they name.
pub fn ai_steps(workflow: &Workflow) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut steps, mut credentials) = (BTreeSet::new(), BTreeSet::new());
    crate::tables::wanted::walk(&workflow.steps, 0, &mut |step| {
        let credential = match &step.kind {
            Kind::Ai(ai) => Some(ai.credential.clone()),
            Kind::App(app) if app.app == "ai" => Some(app.credential.clone()),
            Kind::Agent(agent) => Some(agent.credential.clone()),
            Kind::Extra(extra) => match &**extra {
                crate::extra_steps::ExtraStep::Intake(intake) => intake.credential.clone(),
                _ => None,
            },
            _ => None,
        };
        if let Some(credential) = credential {
            steps.insert(step.name.clone());
            credentials.insert(credential);
        }
    });
    (steps, credentials)
}

/// The credentials steps that ask no model name: a model's credential is given to no such step.
fn other_credentials(definition: &Json) -> BTreeSet<String> {
    fn find(value: &Json, ai: bool, found: &mut BTreeSet<String>, depth: usize) {
        if depth > 64 {
            return;
        }
        match value {
            Json::Array(items) => items.iter().for_each(|v| find(v, ai, found, depth + 1)),
            Json::Object(fields) => {
                for (key, inner) in fields {
                    if key == "credential" && !ai {
                        found.extend(inner.as_str().map(str::to_owned));
                    }
                    // A step's own settings are read as its kind says; what is under them starts afresh.
                    let is_ai = AI_KINDS.contains(&key.as_str()) && inner.is_object();
                    let nested = matches!(key.as_str(), "steps" | "then" | "else" | "default" | "tools");
                    find(inner, is_ai || (ai && !nested), found, depth + 1);
                }
            }
            _ => {}
        }
    }
    let mut found = BTreeSet::new();
    if let Some(steps) = definition.get("steps") {
        find(steps, false, &mut found, 0);
    }
    found
}

/// Effects that ask models for real and nothing else: a request goes out only when it reads (a model's answer) and
/// was built with one of the credentials given for the models; every other request is shown, not sent, as in any
/// test run. Requests to a model are masked on the way as they always are.
pub struct Asking {
    dry: DryRun,
    live: Arc<dyn Effects>,
    credentials: BTreeMap<String, Credential>,
}

impl std::fmt::Debug for Asking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Asking")
    }
}

impl Asking {
    /// `live` sends the models' requests; `credentials` are the models', by the name the steps use.
    pub fn new(dry: DryRun, live: Arc<dyn Effects>, credentials: BTreeMap<String, Credential>) -> Self {
        Self {
            dry,
            live,
            credentials,
        }
    }

    /// Whether `request` was built with one of the models' credentials: it carries one of their secret values.
    fn for_a_model(&self, request: &HttpRequest) -> bool {
        let secrets = self.credentials.values().flat_map(|c| {
            c.fields
                .iter()
                .filter(|(name, value)| {
                    !matches!(name.as_str(), "base_url" | "model" | "api" | "kind") && value.len() >= 8
                })
                .map(|(_, value)| value.as_str())
        });
        let mut carried = request
            .headers
            .iter()
            .map(|(_, v)| v.as_str())
            .chain(std::iter::once(request.url.as_str()))
            .chain(request.query.iter().map(|(_, v)| v.as_str()));
        let secrets: Vec<&str> = secrets.collect();
        carried.any(|text| secrets.iter().any(|s| text.contains(s)))
    }
}

type Pending<'a> = std::pin::Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

impl Effects for Asking {
    fn http<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        if request.read && self.for_a_model(&request) {
            return self.live.http(request);
        }
        self.dry.http(request)
    }
    fn write<'a>(&'a self, topic: &'a str, key: Option<String>, value: String) -> Pending<'a> {
        self.dry.write(topic, key, value)
    }
    fn studio<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        self.dry.studio(request)
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        match self.credentials.get(name) {
            Some(credential) => Ok(credential.clone()),
            None => self.dry.credential(name),
        }
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        self.dry.file(path)
    }
    fn email<'a>(&'a self, request: crate::run::EmailRequest) -> Pending<'a> {
        self.dry.email(request)
    }
    fn script<'a>(&'a self, request: crate::run::ScriptRequest) -> Pending<'a> {
        self.dry.script(request)
    }
    fn sql<'a>(&'a self, request: crate::run::SqlRequest) -> Pending<'a> {
        self.dry.sql(request)
    }
    fn workflow<'a>(&'a self, id: &'a str) -> Pending<'a> {
        self.dry.workflow(id)
    }
    fn database<'a>(&'a self, request: crate::databases::DatabaseRequest) -> Pending<'a> {
        self.dry.database(request)
    }
    fn sleep<'a>(
        &'a self,
        wait: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        self.dry.sleep(wait)
    }
    fn recall<'a>(&'a self, key: &'a str) -> Pending<'a> {
        self.dry.recall(key)
    }
    fn remember<'a>(&'a self, key: &'a str, turns: Option<Value>, keep: std::time::Duration) -> Pending<'a> {
        self.dry.remember(key, turns, keep)
    }
    fn tables(&self) -> crate::tables::Access<'_> {
        self.dry.tables()
    }
    fn variables<'a>(&'a self) -> Pending<'a> {
        self.dry.variables()
    }
    fn samples(&self) -> bool {
        true
    }
    fn stand_in(&self, step: &str) -> Option<Stand> {
        self.dry.stand_in(step)
    }
    fn recorded_turns(&self, step: &str) -> Option<Arc<Vec<crate::agent::recorded::Turn>>> {
        self.dry.recorded_turns(step)
    }
    fn intake_held(&self) -> Option<&crate::intake::Held> {
        self.dry.intake_held()
    }
}

/// One model's result over the cases.
#[derive(Debug, Clone)]
pub struct ModelResult {
    pub model: String,
    pub runs: Vec<CaseRun>,
    /// The tokens its runs' AI steps reported, in and out; none when no step reported any.
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
    pub ms: u64,
    /// The goal over the cases that were measured: the measures added up, and how many cases met it.
    pub measure: Option<Measure>,
}

/// A goal over several cases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measure {
    pub value: Decimal,
    pub of: Option<Decimal>,
    pub met: usize,
    pub measured: usize,
}

impl Measure {
    /// As the table says it: "5 of 6 (83.3%), met in 2 of 3" or "7, met in 2 of 3".
    pub fn says(&self) -> String {
        let total = match self.of.filter(|of| !of.is_zero()) {
            Some(of) => {
                let share = self
                    .value
                    .checked_div(of)
                    .and_then(|s| s.checked_mul(Decimal::ONE_HUNDRED))
                    .unwrap_or_default();
                format!(
                    "{} of {} ({:.1}%)",
                    self.value.normalize(),
                    of.normalize(),
                    share.round_dp(1)
                )
            }
            None => self.value.normalize().to_string(),
        };
        format!("{total}, goal met in {} of {}", self.met, self.measured)
    }
}

/// The tokens the steps of `run` reported (a real answer's `usage`, or a recorded one's).
fn tokens(run: &Json) -> (Option<u64>, Option<u64>) {
    let (mut tokens_in, mut tokens_out) = (None, None);
    for step in run.get("steps").and_then(Json::as_array).into_iter().flatten() {
        let Some(usage) = step.pointer("/result/usage") else {
            continue;
        };
        let of = |names: [&str; 2]| names.iter().find_map(|n| usage.get(*n).and_then(Json::as_u64));
        if let Some(n) = of(["prompt_tokens", "input_tokens"]) {
            tokens_in = Some(tokens_in.unwrap_or(0) + n);
        }
        if let Some(n) = of(["completion_tokens", "output_tokens"]) {
            tokens_out = Some(tokens_out.unwrap_or(0) + n);
        }
    }
    (tokens_in, tokens_out)
}

fn result(model: &str, runs: Vec<CaseRun>) -> ModelResult {
    let add = |a: Option<u64>, b: Option<u64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    };
    let (mut tokens_in, mut tokens_out, mut ms) = (None, None, 0);
    let mut measure: Option<Measure> = None;
    for run in &runs {
        let (i, o) = tokens(&run.run);
        tokens_in = add(tokens_in, i);
        tokens_out = add(tokens_out, o);
        ms += run.run.get("ms").and_then(Json::as_u64).unwrap_or(0);
        if let Some(goal) = run.goal.as_ref().filter(|g| g.value.is_some()) {
            let m = measure.get_or_insert(Measure {
                value: Decimal::ZERO,
                of: None,
                met: 0,
                measured: 0,
            });
            m.value += goal.value.unwrap_or_default();
            if let Some(of) = goal.of {
                m.of = Some(m.of.unwrap_or_default() + of);
            }
            m.measured += 1;
            m.met += usize::from(goal.status == crate::runs::goal::Status::Met);
        }
    }
    ModelResult {
        model: model.to_owned(),
        runs,
        tokens_in,
        tokens_out,
        ms,
        measure,
    }
}

/// What is needed to run the cases for one model after another.
pub struct Swap<'a> {
    /// The workflow as its file says it.
    pub definition: &'a Json,
    pub cases: &'a [Case],
    pub models: &'a [Choice],
    /// A test run's effects: what every step but the AI steps answers with.
    pub base: &'a DryRun,
    /// With these, the AI steps' requests are sent for real: what sends them, and the models' credentials by the
    /// name the steps use. Without, nothing is asked: the AI steps give the answers the cases hold for them.
    pub ask: Option<(Arc<dyn Effects>, BTreeMap<String, Credential>)>,
}

impl std::fmt::Debug for Swap<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never its credentials.
        write!(
            f,
            "Swap of {} model(s) on {} case(s)",
            self.models.len(),
            self.cases.len()
        )
    }
}

impl Swap<'_> {
    fn workflow(&self, choice: &Choice) -> Result<Workflow, String> {
        Workflow::from_json(&with_model(self.definition, choice), None)
    }

    /// Refuses a check that could send more than the models' requests: a credential shared by an AI step and
    /// another step.
    pub fn check(&self) -> Result<(), String> {
        let plain = Workflow::from_json(self.definition, None)?;
        let (steps, _) = ai_steps(&plain);
        if steps.is_empty() {
            return Err("the workflow has no step that asks a model: there is nothing to swap".to_owned());
        }
        if self.models.is_empty() {
            return Err("name the models to try, as --models small-1,large-1".to_owned());
        }
        if let Some((_, credentials)) = &self.ask {
            let others = other_credentials(self.definition);
            if let Some(shared) = credentials.keys().find(|name| others.contains(*name)) {
                return Err(format!(
                    "the credential {shared} is used by a step that asks no model too: give the AI steps a credential \
                     of their own, so that only their requests are sent"
                ));
            }
            for choice in self.models {
                let (_, named) = ai_steps(&self.workflow(choice)?);
                if let Some(missing) = named.iter().find(|name| !credentials.contains_key(*name)) {
                    return Err(format!(
                        "{}: no credential given for {missing}, which its AI steps use",
                        choice.name()
                    ));
                }
            }
        }
        Ok(())
    }

    /// The tokens the AI steps' requests would send, over every case and model: an estimate from the requests'
    /// length, and whether it is a lower bound (an agent asks again after each tool call). None when it cannot be
    /// said.
    pub async fn estimate(&self) -> Option<(u64, bool)> {
        let choice = self.models.first()?;
        let workflow = self.workflow(choice).ok()?;
        let (steps, _) = ai_steps(&workflow);
        let mut agents = false;
        crate::tables::wanted::walk(&workflow.steps, 0, &mut |step| {
            agents |= matches!(step.kind, Kind::Agent(_));
        });
        let mut characters = 0usize;
        for case in self.cases {
            // Every step but the AI steps answered as in the case; the AI steps show the request they would send.
            let mut answers = Answers::of_case(case);
            steps.iter().for_each(|s| answers.forget(s));
            let effects = DryRun {
                answers: Some(Arc::new(answers)),
                ..self.base.clone()
            };
            let input = case
                .input
                .clone()
                .or_else(|| self.definition.get("sample").cloned())?;
            let event = Event {
                value: Value::from_json(&input),
                details: Value::from_json(&serde_json::json!({ "trigger": "test" })),
            };
            let run = crate::run::run(&workflow, &event, &effects).await.to_json();
            for step in run.get("steps").and_then(Json::as_array).into_iter().flatten() {
                let asked = steps.contains(step.get("name").and_then(Json::as_str).unwrap_or_default());
                if let (true, Some(body)) = (asked, step.pointer("/result/request/body/content")) {
                    characters += body.to_string().chars().count();
                }
            }
        }
        if characters == 0 {
            return None;
        }
        let each = u64::try_from(characters.div_ceil(CHARS_A_TOKEN)).ok()?;
        Some((each * u64::try_from(self.models.len()).ok()?, agents))
    }

    /// Runs every case for each model, in the order the models were named.
    pub async fn run(&self) -> Result<Vec<ModelResult>, String> {
        let mut results = Vec::new();
        for choice in self.models {
            let workflow = self
                .workflow(choice)
                .map_err(|e| format!("{}: {e}", choice.name()))?;
            let (steps, _) = ai_steps(&workflow);
            let sample = self.definition.get("sample");
            let mut runs = Vec::new();
            for case in self.cases {
                let mut answers = Answers::of_case(case);
                match &self.ask {
                    // Asked for real: the AI steps run; every other step keeps its answer.
                    Some(_) => steps.iter().for_each(|s| answers.forget(s)),
                    // On recorded answers: this model's, where the case holds them.
                    None => {
                        let recorded = case
                            .models
                            .get(&choice.name())
                            .or_else(|| case.models.get(&choice.model));
                        for (step, value) in recorded.into_iter().flatten() {
                            answers.always(step, Stand::Gives(Value::from_json(value)));
                        }
                    }
                }
                let dry = DryRun {
                    answers: None,
                    ..self.base.clone()
                };
                let run = match &self.ask {
                    Some((live, credentials)) => {
                        let mut asking = Asking::new(dry, Arc::clone(live), credentials.clone());
                        asking.dry.answers = Some(Arc::new(answers));
                        super::run_with(&workflow, case, &asking, sample).await
                    }
                    None => {
                        let effects = DryRun {
                            answers: Some(Arc::new(answers)),
                            ..dry
                        };
                        super::run_with(&workflow, case, &effects, sample).await
                    }
                };
                runs.push(run);
            }
            results.push(result(&choice.name(), runs));
        }
        Ok(results)
    }
}

/// A number with its thousands apart: 12,480.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The results side by side, in the order the models were named: a table, then what each model's failing cases
/// differed in. Nothing in it ranks the models.
pub fn table(results: &[ModelResult], prices: Option<&crate::prices::PriceList>) -> String {
    let tokens = |n: Option<u64>| n.map_or_else(|| "not reported".to_owned(), grouped);
    // What the tokens cost by a price list given: said only for a model the list has a price for.
    let cost = |r: &ModelResult| -> String {
        let name = r.model.split('@').next().unwrap_or_default();
        let priced = prices.and_then(|list| Some((list, list.price_of(name)?)));
        match (priced, r.tokens_in, r.tokens_out) {
            (Some((list, price)), Some(tokens_in), tokens_out) => {
                let part =
                    |tokens: u64, price: Decimal| Decimal::from(tokens) * price / Decimal::from(1_000_000u32);
                let amount = part(tokens_in, price.input) + part(tokens_out.unwrap_or(0), price.output);
                format!(
                    "{} (prices set {})",
                    crate::prices::money(amount, &list.currency),
                    price.set
                )
            }
            (Some(_), None, _) => "tokens not reported".to_owned(),
            (None, ..) => "no price".to_owned(),
        }
    };
    let rows: Vec<Vec<String>> = results
        .iter()
        .map(|r| {
            let passed = r.runs.iter().filter(|c| c.passed).count();
            #[allow(clippy::cast_precision_loss)] // milliseconds shown as seconds
            let seconds = r.ms as f64 / 1000.0;
            let mut row = vec![
                r.model.clone(),
                format!("{passed} of {}", r.runs.len()),
                r.measure.as_ref().map_or_else(|| "-".to_owned(), Measure::says),
                tokens(r.tokens_in),
                tokens(r.tokens_out),
                format!("{seconds:.1} s"),
            ];
            if prices.is_some() {
                row.push(cost(r));
            }
            row
        })
        .collect();
    let mut head: Vec<String> = [
        "model",
        "cases passed",
        "measure",
        "tokens in",
        "tokens out",
        "time",
    ]
    .iter()
    .map(|h| (*h).to_owned())
    .collect();
    if prices.is_some() {
        head.push("cost".to_owned());
    }
    let width = |i: usize| {
        rows.iter()
            .map(|r| r.get(i).map_or(0, String::len))
            .chain(std::iter::once(head.get(i).map_or(0, String::len)))
            .max()
            .unwrap_or(0)
    };
    let line = |cells: &[String]| {
        let joined: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{c:w$}", w = width(i)))
            .collect();
        format!("{}\n", joined.join("  ").trim_end())
    };
    let mut out = line(&head);
    for row in &rows {
        out.push_str(&line(row));
    }
    for r in results {
        for case in r.runs.iter().filter(|c| !c.passed) {
            for differed in &case.differed {
                out.push_str(&format!("  {} - {}: {differed}\n", r.model, case.name));
            }
        }
    }
    out
}

/// The results as JSON, for a program to read.
pub fn to_json(results: &[ModelResult]) -> Json {
    Json::Array(
        results
            .iter()
            .map(|r| {
                serde_json::json!({
                    "model": r.model,
                    "cases": r.runs.iter().map(CaseRun::to_json).collect::<Vec<_>>(),
                    "passed": r.runs.iter().filter(|c| c.passed).count(),
                    "tokens_in": r.tokens_in,
                    "tokens_out": r.tokens_out,
                    "ms": r.ms,
                    "measure": r.measure.as_ref().map(Measure::says),
                })
            })
            .collect(),
    )
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod tests;
