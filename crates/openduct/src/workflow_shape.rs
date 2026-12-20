// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct workflow shape`: what a running studio keeps of the shape of a workflow's answers - for each step,
//! the fields the workflow reads from its answer and their kinds - and, with `--accept`, a step's new answer taken
//! as it is, so its shape is learned again from the next run. Signs in with an API token, as `pull` and `push` do.

use serde_json::{Value, json};

use crate::studio_client::{Client, Failure, StudioArgs};

#[derive(Debug, clap::Args)]
pub(crate) struct ShapeArgs {
    /// The workflow, by its id or its name.
    workflow: String,
    #[command(flatten)]
    studio: StudioArgs,
    /// Take this step's answer as it is now: what was kept of it is forgotten and learned again.
    #[arg(long, value_name = "STEP", conflicts_with = "accept_all")]
    accept: Option<String>,
    /// Take every step's answer as it is now.
    #[arg(long)]
    accept_all: bool,
}

fn refused(failure: &Failure) -> String {
    if failure.status == 0 {
        failure.message.clone()
    } else {
        format!("the studio answered {}: {}", failure.status, failure.message)
    }
}

/// The id of the workflow called `asked` (its id, or its name) in the token's workspace.
async fn id_of(client: &Client, asked: &str) -> Result<String, String> {
    let listed = client.get("/api/workflows").await.map_err(|f| refused(&f))?;
    let all = listed.get("workflows").and_then(Value::as_array);
    let text = |w: &Value, key: &str| w.get(key).and_then(Value::as_str).map(str::to_owned);
    let found: Vec<String> = all
        .into_iter()
        .flatten()
        .filter(|w| text(w, "id").as_deref() == Some(asked) || text(w, "name").as_deref() == Some(asked))
        .filter_map(|w| text(w, "id"))
        .collect();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!(
            "no workflow with the id or the name {asked:?} in this workspace"
        )),
        _ => Err(format!(
            "several workflows are called {asked:?}: give the id of one"
        )),
    }
}

/// What is kept, a line for each path.
fn printed(shape: &Value) {
    let Some(steps) = shape.as_object().filter(|s| !s.is_empty()) else {
        println!("nothing is kept yet: a shape is learned from the workflow's runs");
        return;
    };
    for (step, paths) in steps {
        println!("{step}:");
        for path in paths.as_array().into_iter().flatten() {
            let word = |key: &str| path.get(key).and_then(Value::as_str).unwrap_or_default();
            let is = |key: &str| path.get(key).and_then(Value::as_bool) == Some(true);
            let state = if is("sometimes_missing") {
                "missing in some runs: its absence is no change"
            } else if is("settled") {
                "settled: a run that finds it gone says so"
            } else {
                "being learned"
            };
            println!(
                "  {}  {}  since {}  ({state})",
                word("path"),
                word("kind"),
                word("since")
            );
        }
    }
}

pub(crate) async fn command(args: ShapeArgs) -> Result<(), String> {
    let client = Client::new(&args.studio)?;
    let id = id_of(&client, &args.workflow).await?;
    let body = if args.accept.is_some() || args.accept_all {
        client
            .post(
                &format!("/api/workflows/{id}/shape/accept"),
                &json!({ "step": args.accept }),
            )
            .await
    } else {
        client.get(&format!("/api/workflows/{id}/shape")).await
    }
    .map_err(|f| refused(&f))?;
    if args.studio.json {
        println!("{body}");
        return Ok(());
    }
    match (&args.accept, args.accept_all) {
        (Some(step), _) => println!("{step}: its answer is taken as it is now, and learned again"),
        (None, true) => println!("every step's answer is taken as it is now, and learned again"),
        (None, false) => {}
    }
    printed(body.get("shape").unwrap_or(&Value::Null));
    Ok(())
}
