// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct workflow compare-models`: a workflow's kept cases run once for each model named, its AI steps asking
//! that model, and the results set side by side - cases passed, the goal's measure, tokens in and out, time.
//!
//! Without `--ask` nothing is sent: each AI step gives the answer its case holds for it, so the check can be tried
//! and a recorded comparison repeated with no model at hand. With `--ask` and the models' credentials, the AI
//! steps' requests - and no others - are sent, masked as requests to a model always are; how many tokens that is
//! likely to send is said before the first request, and what was used after the last.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openduct_flow::cases::models::{self, Choice, Swap};
use openduct_flow::{Credential, Live};

#[derive(Debug, clap::Args)]
pub(crate) struct ModelsArgs {
    /// The workflow file (YAML or JSON).
    file: PathBuf,
    /// The models to try, by the names their service knows them by, with commas between: small-1,large-1. A model
    /// at another service is written name@credential, with that credential's file given too.
    #[arg(long, value_delimiter = ',', required = true)]
    models: Vec<String>,
    /// A folder of case files; without it, the cases of the workflow (in it, and in `<file>.cases` beside it).
    #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "DIR")]
    cases: Option<String>,
    /// Ask the models for real. Without it nothing is sent: each AI step gives the answer its case holds for it.
    #[arg(long)]
    ask: bool,
    /// A model's credential, as name=file: the credential's name as the workflow's AI steps use it, and a file only
    /// you may read (chmod 600) holding base_url=, api_key= and, for a service that needs it, api=. Give one for
    /// each credential the AI steps name. Needed with --ask.
    #[arg(long = "credential", value_name = "NAME=FILE")]
    credentials: Vec<String>,
    /// A price list, to say what each model's tokens cost: a file (YAML or JSON) with currency: and prices:, each a
    /// model with its input and output price for a million tokens. OpenDuct comes with no prices.
    #[arg(long, value_name = "FILE")]
    prices: Option<PathBuf>,
    /// Print the results as JSON.
    #[arg(long)]
    json: bool,
    /// A folder its lookup files are read from.
    #[arg(long)]
    files_dir: Option<PathBuf>,
    /// A folder of apps of your own, beside those OpenDuct comes with.
    #[arg(long, env = "OPENDUCT_APPS_DIR")]
    apps_dir: Option<PathBuf>,
    /// A folder of workflow files the workflow's `run_workflow` steps find the workflows they run in.
    #[arg(long)]
    workflows_dir: Option<PathBuf>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

/// The models' credentials, each read from its file.
fn credentials(given: &[String]) -> Result<BTreeMap<String, Credential>, String> {
    let mut out = BTreeMap::new();
    for one in given {
        let (name, file) = one
            .split_once('=')
            .map(|(name, file)| (name.trim(), file.trim()))
            .filter(|(name, file)| !name.is_empty() && !file.is_empty())
            .ok_or_else(|| format!("--credential {one}: write it as name=file"))?;
        let mut fields = crate::secrets_file::read(Path::new(file))?;
        let kind = fields.remove("kind").unwrap_or_else(|| "ai".to_owned());
        out.insert(name.to_owned(), Credential { kind, fields });
    }
    Ok(out)
}

pub(crate) async fn command(args: ModelsArgs) -> Result<(), String> {
    if let Some(dir) = &args.apps_dir {
        openduct_flow::app_files::add_dir(dir)?;
    }
    let text = std::fs::read_to_string(&args.file)
        .map_err(|e| format!("cannot read {}: {e}", args.file.display()))?;
    let definition =
        openduct_studio::workflow_files::read(&args.file.display().to_string(), &text)?.definition;
    let workflow = openduct_flow::Workflow::from_json(&definition, None)
        .map_err(|e| format!("{}: {e}", args.file.display()))?;
    let cases = crate::workflow_cases::of(&args.file, &workflow, args.cases.as_deref().map(Path::new))?;
    openduct_flow::cases::check(&workflow.steps, &cases)
        .map_err(|e| format!("{}: {e}", args.file.display()))?;
    let chosen: Vec<Choice> = args
        .models
        .iter()
        .map(|m| Choice::read(m))
        .collect::<Result<_, _>>()?;
    let ask = if args.ask {
        let credentials = credentials(&args.credentials)?;
        if credentials.is_empty() {
            return Err(
                "--ask needs the models' credentials: --credential name=file for each credential the AI steps name"
                    .to_owned(),
            );
        }
        // Run by whoever runs it, from this machine: a model on this machine's own network is reached.
        let live: Arc<dyn openduct_flow::Effects> = Arc::new(Live::new("127.0.0.1:9", true)?);
        Some((live, credentials))
    } else {
        if !args.credentials.is_empty() {
            return Err("--credential is for --ask: without it no model is asked".to_owned());
        }
        None
    };
    let beside = crate::workflow_cases::Beside {
        files_dir: args.files_dir.as_deref(),
        workflows_dir: args.workflows_dir.as_deref(),
    };
    let base = beside.effects();
    let swap = Swap {
        definition: &definition,
        cases: &cases,
        models: &chosen,
        base: &base,
        ask,
    };
    swap.check()?;
    let quiet = args.json;
    if swap.ask.is_some() && !quiet {
        let runs = cases.len() * chosen.len();
        match swap.estimate().await {
            Some((tokens, at_least)) => println!(
                "Asking {} model(s) on {} case(s), {runs} runs: about {}{tokens} tokens in all will be sent (estimated \
                 from the requests' length, {} characters a token); the tokens that come back are not known before \
                 asking.",
                chosen.len(),
                cases.len(),
                if at_least { "at least " } else { "" },
                4
            ),
            None => println!(
                "Asking {} model(s) on {} case(s), {runs} runs: how many tokens that sends is unknown before asking.",
                chosen.len(),
                cases.len()
            ),
        }
    }
    let results = swap.run().await?;
    if args.json {
        println!("{}", models::to_json(&results));
        return Ok(());
    }
    let prices = match &args.prices {
        Some(file) => {
            let text =
                std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
            let json = openduct_flow::yaml_to_json(&text).map_err(|e| format!("{}: {e}", file.display()))?;
            let today = openduct_flow::runner::iso(now_ms())
                .chars()
                .take(10)
                .collect::<String>();
            let list = openduct_flow::prices::PriceList::read(&json, &today, None)
                .map_err(|e| format!("{}: {e}", file.display()))?;
            Some(list)
        }
        None => None,
    };
    print!("{}", models::table(&results, prices.as_ref()));
    if let Some(file) = &args.prices {
        println!(
            "Cost: the tokens as reported, times the prices in {} - prices you set, not OpenDuct's.",
            file.display()
        );
    }
    let total = |pick: fn(&models::ModelResult) -> Option<u64>| -> Option<u64> {
        results
            .iter()
            .filter_map(pick)
            .fold(None, |sum, n| Some(sum.unwrap_or(0) + n))
    };
    if swap.ask.is_some() {
        match (total(|r| r.tokens_in), total(|r| r.tokens_out)) {
            (None, None) => println!("Asked for real. The models reported no token counts."),
            (tokens_in, tokens_out) => println!(
                "Asked for real: {} tokens in and {} tokens out in all, as the models reported them.",
                tokens_in.unwrap_or(0),
                tokens_out.unwrap_or(0)
            ),
        }
        println!(
            "Only the AI steps' requests were sent, masked as requests to a model are; every other step answered \
             with its stand-in."
        );
    } else {
        println!(
            "Nothing was sent and no model was asked: each AI step gave the answer its case holds for that model \
             (models: in the case), or for any (answers:). To ask the models, add --ask and their credentials."
        );
    }
    println!("The checks are comparisons written into the cases; no model graded another's answer.");
    Ok(())
}
