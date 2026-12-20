// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What each kind of step is called in a run's record, and a while as a workflow writes it.

use crate::model::Kind;

pub(super) fn kind_name(kind: &Kind) -> &'static str {
    match kind {
        // computer use
        Kind::Computer(_) => "computer",
        Kind::Set(_) => "set",
        Kind::Where(_) => "where",
        Kind::If { .. } => "if",
        Kind::ForEach { .. } => "for_each",
        Kind::Parallel(_) => "parallel",
        Kind::Repeat(r) if r.rounds.is_some() => "rounds",
        Kind::Repeat(_) => "repeat",
        Kind::Http(_) => "http",
        Kind::Lookup { .. } => "lookup",
        Kind::Sql { .. } => "postgres",
        Kind::Email(_) => "email",
        Kind::Switch { .. } => "switch",
        Kind::Merge(_) => "merge",
        Kind::List(_) => "list",
        Kind::Group(_) => "group",
        Kind::Respond(_) => "respond",
        Kind::RunWorkflow { .. } => "run_workflow",
        Kind::DateTime(_) => "datetime",
        Kind::Script { language, .. } => language,
        Kind::App(app) => app.app,
        Kind::Defined(d) => d.app.id.as_str(),
        Kind::Topic { .. } => "topic",
        Kind::Wait(_) => "wait",
        Kind::Stop { .. } => "stop",
        Kind::Ai(ai) => ai.kind_name(), // more AI steps
        Kind::Agent(_) => "agent",      // AI agents
        Kind::Memory(_) => "memory",
        Kind::Guard(_) => "guard",
        Kind::Mcp(_) => "mcp",          // MCP
        Kind::Retrieval(r) => r.kind(), // retrieval
        // forms-and-resume
        Kind::Pause(p) => p.kind_name(),
        Kind::Table(_) => "table",              // data tables
        Kind::State(_) => "state",              // data tables
        Kind::Extract(_) => "extract_file",     // files
        Kind::Convert(_) => "convert",          // files
        Kind::FileDetails(_) => "file_details", // files
        Kind::Database(q) => q.db.name(),       // sql databases
        Kind::Mongo(_) => "mongodb",
        Kind::Ldap(_) => "ldap",
        Kind::Storage(s) => s.kind_name(), // storage
        Kind::Browser(_) => "browser",     // browser
        Kind::Web(_) => "web",             // web
        Kind::Mailbox(_) => "mailbox",     // messaging
        Kind::Shell(s) => s.kind_name(),   // command and SSH
        Kind::Data(d) => d.kind_name(),    // data steps
        Kind::RunData(_) => "run_data",    // a run's own data
        Kind::Extra(e) => e.kind_name(),
    }
}

/// A while as a workflow writes it: `90s`, `10m`, `2h`.
pub(super) fn span(d: std::time::Duration) -> String {
    let s = d.as_secs();
    match s {
        0 => format!("{}ms", d.as_millis()),
        s if s % 3600 == 0 => format!("{}h", s / 3600),
        s if s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}
