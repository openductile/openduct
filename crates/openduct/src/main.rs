// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct`: run the broker, and look after it.
//!
//! ```text
//! openduct serve                                      a durable broker on 127.0.0.1:9092, kept in the workspace
//! openduct serve --memory                             a broker that keeps nothing on disk
//! openduct topic create sensors --partitions 3       make a topic
//! openduct topic list                                 list topics
//! openduct topic delete sensors                       delete a topic and its data
//! openduct send sensors '{"temp_c": 21.4}'            send a message (or one per line of standard input)
//! openduct read sensors                               print what a topic holds (--follow to keep waiting)
//! openduct pipeline run orders-clean.yaml             run a pipeline (also: check, test)
//! openduct health                                     is the broker up? (exit status 0 or 1)
//! openduct status                                     where everything is kept, and how big it is
//! openduct backup [--to <where>] [--keep N]            the whole installation in one file, while it runs
//! openduct backup --drill latest --key-file <key>      prove a backup restores: put back, started paused, checked
//! openduct restore <backup> --key-file <key>          ... and back, on this machine or another
//! openduct restore <backup> --test-copy --key-file <key>   a copy to look at: paused, reaching nothing outside
//! openduct go-live --workspace <test copy>           make a test copy the real installation from its next start
//! ```
//!
//! Every `serve` option can also be set by an environment variable (`OPENDUCT_LISTEN`, `OPENDUCT_WORKSPACE`, ...),
//! which suits containers and service managers.

#![forbid(unsafe_code)]

// developer CI/CD: the command line against a running studio.
#[cfg(feature = "studio")]
mod studio_client;
#[cfg(feature = "studio")]
mod workflow_remote;

mod admin;
#[cfg(feature = "studio")]
mod app_cmd;
#[cfg(feature = "studio")]
mod app_gen; // app generator
#[cfg(feature = "studio")]
mod app_try;
mod backup; // a whole installation in one file, and back
#[cfg(feature = "studio")]
mod build_mcp; // an MCP server for an AI coding assistant writing workflow files: pushes drafts only
mod closed_pipe;
mod cluster;
mod cluster_cmd;
mod codec;
#[cfg(feature = "studio")]
mod init_cmd; // a starter project for writing workflows as files
mod messages;
mod metrics_http;
mod otel_log;
#[cfg(feature = "studio")]
mod packages_cmd; // steps on this machine's Python and Node.js
#[cfg(feature = "pipelines")]
mod pipeline;
#[cfg(feature = "studio")]
mod reference; // what a workflow file may say, from the reader's lists, the apps and the templates
#[cfg(feature = "studio")]
mod schema_cmd; // the JSON Schema of a workflow file
#[cfg(any(feature = "pipelines", feature = "studio"))]
mod secrets_file;
mod security_args;
mod serve;
#[cfg(feature = "studio")]
mod start;
mod status_cmd; // where the installation keeps its work, and how big it is
#[cfg(feature = "studio")]
mod workflow;
#[cfg(feature = "studio")]
mod workflow_cases; // kept cases: a workflow run on them, and two versions compared
#[cfg(feature = "studio")]
mod workflow_contract; // a workflow's contract: its callers in a folder checked, its samples held to it
#[cfg(feature = "studio")]
mod workflow_folder; // test runs: the workflows a run_workflow step finds in a folder
#[cfg(feature = "studio")]
mod workflow_models; // a model-swap check: the same cases, another model
#[cfg(feature = "studio")]
mod workflow_replay;
#[cfg(feature = "studio")]
mod workflow_shape; // the shape kept of a workflow's answers, shown and accepted
#[cfg(feature = "studio")]
mod workflow_sheet; // a workflow's handover sheet
mod workspace; // the one folder an installation keeps its work in // a kept run put through a workflow file again, and kept as a case

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "openduct", version, about = "OpenDuct: workflows and streams of events, in one program", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Start OpenDuct: the broker and the studio, the page in the browser where workflows are built. Open the
    /// address it prints.
    #[cfg(feature = "studio")]
    Start(Box<start::StartArgs>),
    /// Check a workflow file, or try it out on sample events without sending anything.
    #[cfg(feature = "studio")]
    #[command(subcommand)]
    Workflow(workflow::WorkflowCommand),
    /// Build an app: start one, check it, run its recorded exchanges, try an action (see docs/apps.md).
    #[cfg(feature = "studio")]
    #[command(subcommand)]
    App(app_cmd::AppCommand),
    /// A folder to write workflows in as files: an example workflow, the JSON Schema of a workflow file for the
    /// editor, and AGENTS.md - how files are written, checked, tried and pushed - for an AI coding assistant.
    #[cfg(feature = "studio")]
    Init(init_cmd::InitArgs),
    /// What a workflow file may say: its settings, how formulas are written, the triggers and kinds of step, and
    /// the apps - with real examples from the templates this program carries.
    #[cfg(feature = "studio")]
    Reference(reference::ReferenceArgs),
    /// An MCP server on standard input and output, for an AI coding assistant writing workflows as files: the apps,
    /// the reference and the schema; a file checked and tested; workflows pushed to a studio as drafts, switched off.
    #[cfg(feature = "studio")]
    Mcp(build_mcp::McpArgs),
    /// JSON Schemas of the files OpenDuct reads, for an editor.
    #[cfg(feature = "studio")]
    #[command(subcommand)]
    Schema(schema_cmd::SchemaCommand),
    /// The packages of steps that run on this machine's Python and Node.js: install them ahead of runs, list them,
    /// forget one.
    #[cfg(feature = "studio")]
    #[command(subcommand)]
    Packages(packages_cmd::PackagesCommand),
    /// Run the broker alone until it is stopped (Ctrl-C or SIGTERM).
    Serve(Box<serve::ServeArgs>),
    /// Create, list and delete topics.
    #[command(subcommand)]
    Topic(admin::TopicCommand),
    /// A cluster's brokers and partitions: status, spreading partitions evenly, taking a broker out.
    #[command(subcommand)]
    Cluster(cluster_cmd::ClusterCommand),
    /// Send messages to a topic: given on the command line, or one per line of standard input.
    Send(messages::SendArgs),
    /// Print the messages a topic holds, and optionally wait for more.
    Read(messages::ReadArgs),
    /// Check, try out, or run a pipeline: read a topic, change each message with expressions, write another.
    #[cfg(feature = "pipelines")]
    #[command(subcommand)]
    Pipeline(pipeline::PipelineCommand),
    /// Check that a broker answers; exits 0 when it does, 1 when it does not. With --ready, that it can be relied
    /// on: it has joined its cluster and every partition it holds is started, led and level with its leader.
    Health(admin::HealthArgs),
    /// Names that may sign in with SCRAM: added with a password read from standard input, or removed.
    #[command(subcommand)]
    User(security_args::UserCommand),
    /// Where this machine's installation keeps its work - the workspace folder - what is in it and how big it is,
    /// whether it is running, and its last backup.
    Status(status_cmd::StatusArgs),
    /// Backs up the whole installation into one file, while it runs: its workflows, pipelines, credentials (still
    /// sealed), accounts, tables, runs, history and CatchErr. Never the key that opens the credentials. With
    /// --drill, proves a backup restores.
    Backup(backup::BackupArgs),
    /// Puts a backup back, into an empty workspace (or with --replace): every file checked first. With --test-copy,
    /// as a copy to look at that acts on nothing.
    Restore(backup::RestoreArgs),
    /// Takes a restore test copy's marker off: from its next start it is live - its schedules fire, its webhooks
    /// run, its steps reach outside. Refused while it runs.
    GoLive(backup::test_copy::GoLiveArgs),
}

/// The stack of each runtime thread. An expression's parser and evaluator recurse once per level; release builds
/// hold OpenDuct's expression limits in 2 MiB with a wide margin, and this leaves room for a debug build too.
const THREAD_STACK: usize = 16 * 1024 * 1024;

fn main() -> ExitCode {
    // A workflow's script, in a process of its own - or a step's own interpreter, confined first: before anything
    // else of the program starts.
    #[cfg(feature = "studio")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == openduct_script::CHILD_ARG || a == openduct_script::RUNTIME_ARG)
    {
        return openduct_script::child::main();
    }
    // A command whose reader went away (`| head -1`) ends quietly, whichever line it was writing.
    closed_pipe::end_quietly();
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(THREAD_STACK)
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("openduct: cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    // The command runs on a thread of its own, with the workers' stack: on the main thread (8 MiB on macOS - the
    // system's size, not one set here) a debug build's deep run, a workflow that runs another or its kept cases,
    // overflowed it and the command died.
    let command = cli.command;
    let worker = std::thread::Builder::new()
        .name("openduct".to_owned())
        .stack_size(THREAD_STACK)
        .spawn(move || {
            runtime.block_on(async move {
                match command {
                    #[cfg(feature = "studio")]
                    Command::Start(args) => start::run(*args).await,
                    #[cfg(feature = "studio")]
                    Command::Workflow(command) => workflow::command(command).await,
                    #[cfg(feature = "studio")]
                    Command::App(command) => app_cmd::command(command).await,
                    #[cfg(feature = "studio")]
                    Command::Init(args) => init_cmd::command(&args),
                    #[cfg(feature = "studio")]
                    Command::Reference(args) => reference::command(&args),
                    #[cfg(feature = "studio")]
                    Command::Schema(command) => schema_cmd::command(command),
                    #[cfg(feature = "studio")]
                    Command::Mcp(args) => build_mcp::run(args).await,
                    #[cfg(feature = "studio")]
                    Command::Packages(command) => packages_cmd::command(command).await,
                    Command::Serve(args) => serve::run(*args).await,
                    Command::Topic(command) => admin::topic(command).await,
                    Command::Cluster(command) => cluster_cmd::run(command).await,
                    Command::Send(args) => messages::send(args).await,
                    Command::Read(args) => messages::read(args).await,
                    #[cfg(feature = "pipelines")]
                    Command::Pipeline(command) => pipeline::command(command).await,
                    Command::Health(args) => admin::health(args).await,
                    Command::User(command) => security_args::user(command),
                    Command::Status(args) => status_cmd::run(&args),
                    Command::Backup(args) => backup::backup(args).await,
                    Command::Restore(args) => backup::restore(args).await,
                    Command::GoLive(args) => backup::test_copy::go_live(&args),
                }
            })
        });
    let outcome = match worker {
        Ok(thread) => match thread.join() {
            Ok(outcome) => outcome,
            Err(panic) => std::panic::resume_unwind(panic),
        },
        Err(e) => {
            eprintln!("openduct: cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            // developer CI/CD: a command may end with a code of its own and nothing more to say.
            if !message.is_empty() {
                eprintln!("openduct: {message}");
            }
            ExitCode::from(failure_code())
        }
    }
}

/// The exit code of a command that failed: 1, or a workflow command's own (developer CI/CD).
fn failure_code() -> u8 {
    #[cfg(feature = "studio")]
    {
        workflow_remote::exit_code()
    }
    #[cfg(not(feature = "studio"))]
    {
        1
    }
}
