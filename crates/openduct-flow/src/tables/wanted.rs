// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The data tables and lookup files a workflow uses, worked out from its steps: which a workspace must have before
//! the workflow runs, the columns its steps give each table - so a table not made yet can be offered, made with them
//! - and the empty stand-in a test run uses for a table not made yet. // test runs and needs
//!
//! A table's columns are those an insert, an upsert or an update writes (its `row` and `set`), then those a condition
//! or a sort reads; each is text unless its value says otherwise: a number, true or false, a time, or a record or a
//! list (JSON). A value is what its template gives where it is worked out: the sample a test runs on, or the run. A
//! column a `get` finds the nearest rows by is a vector - as long as the vector it is compared with, when that can be
//! worked out - and so is one written with an `embed` step's `embedding`.

use openduct_expr::{Env, Value};
use serde_json::Value as Json;

use super::{Column, ColumnType, MAX_COLUMNS, MAX_TABLES, SYSTEM_COLUMNS, name_problem};
use crate::model::tables::{Filter, NewRows, TableAction, TableStep};
use crate::model::{Kind, Step, Tree};

/// The most lookup files listed.
const MAX_FILES: usize = 50;
/// How deep steps are followed, one inside another.
const MAX_DEPTH: usize = 16;

/// A table a workflow uses: its name, and the columns its steps give it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub name: String,
    pub columns: Vec<Column>,
}

/// Every table the steps use - in their branches, loops, categories and agents' tools too - each once, in the order
/// first used, with the columns all its steps give it.
pub fn tables(steps: &[Step], env: &Env<'_>) -> Vec<Wanted> {
    let mut embedders: Vec<String> = Vec::new();
    walk(steps, 0, &mut |step| {
        if matches!(&step.kind, Kind::App(app) if app.app == "embed") {
            embedders.push(step.name.clone());
        }
    });
    let mut out: Vec<Wanted> = Vec::new();
    walk(steps, 0, &mut |step| {
        let mut used = Vec::new();
        // vector stores: an agent's memory kept in a data table wants that table, with its three columns.
        match (&step.kind, crate::agent::stores::memory_table(step)) {
            (_, Some(memory)) => used.push(memory),
            (Kind::Table(t), None) => used.push((t.table.clone(), given(t, env, &embedders))),
            _ => {}
        }
        // A conversation's records kept in a data table: the same three columns as an agent's memory.
        if let Kind::Extra(extra) = &step.kind
            && let crate::extra_steps::ExtraStep::Intake(intake) = &**extra
            && let Some(table) = intake.table()
        {
            used.push(table);
        }
        // A data table an agent uses as a tool wants the columns the tool names.
        if let Kind::Agent(agent) = &step.kind {
            for tool in &agent.tools {
                if let crate::agent::ToolKind::Table(def) = &tool.does {
                    used.push((def.table.clone(), tool_columns(def, env)));
                }
            }
        }
        for (table, given) in used {
            let at = match out.iter().position(|w| w.name == table) {
                Some(at) => at,
                None if out.len() < MAX_TABLES => {
                    out.push(Wanted {
                        name: table.clone(),
                        columns: Vec::new(),
                    });
                    out.len() - 1
                }
                None => continue,
            };
            if let Some(wanted) = out.get_mut(at) {
                for column in given {
                    add(&mut wanted.columns, column);
                }
            }
        }
    });
    out
}

/// The columns a data table an agent uses as a tool gives its table: those its scope compares (of its values' types),
/// its key, and those the model sees.
fn tool_columns(def: &crate::agent::table_tool::TableToolDef, env: &Env<'_>) -> Vec<Column> {
    let mut out = Vec::new();
    if let Filter::Tests { tests, .. } = &def.scope {
        for test in tests {
            let kind = test
                .value
                .as_ref()
                .and_then(|t| t.value(env).ok())
                .map_or(ColumnType::Text, |v| kind_of_value(&v));
            add(
                &mut out,
                Column {
                    name: test.column.clone(),
                    kind,
                },
            );
        }
    }
    for name in def.key.iter().chain(def.columns.iter().flatten()) {
        add(
            &mut out,
            Column {
                name: name.clone(),
                kind: ColumnType::Text,
            },
        );
    }
    out
}

/// Every lookup file the steps read, each once, in the order first read.
pub fn files(steps: &[Step]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    walk(steps, 0, &mut |step| {
        if let Kind::Lookup { file, .. } = &step.kind
            && !out.contains(file)
            && out.len() < MAX_FILES
        {
            out.push(file.clone());
        }
    });
    out
}

/// The columns one table step gives its table: those it writes, then those it reads.
pub fn columns(step: &TableStep, env: &Env<'_>) -> Vec<Column> {
    given(step, env, &[])
}

/// [`columns`], knowing which steps make embeddings (`embedders`): a column written with one's `embedding` is a
/// vector.
fn given(step: &TableStep, env: &Env<'_>, embedders: &[String]) -> Vec<Column> {
    let mut out = Vec::new();
    let written: &[(String, Tree)] = match &step.action {
        TableAction::Insert(NewRows::One(row)) | TableAction::Upsert { row, .. } => row,
        TableAction::Update { set, .. } => set,
        _ => &[],
    };
    for (name, tree) in written {
        let kind = if embedding_of(tree, embedders) {
            ColumnType::Vector(None)
        } else {
            kind_of_tree(tree, env)
        };
        add(
            &mut out,
            Column {
                name: name.clone(),
                kind,
            },
        );
    }
    if let TableAction::Get { nearest: Some(n), .. } = &step.action {
        // As long as the vector it is compared with, when the sample gives it.
        let length = match crate::run::tree(&n.to, env) {
            Ok(Value::List(items)) => u16::try_from(items.len())
                .ok()
                .filter(|d| (1..=super::MAX_DIMENSIONS).contains(d)),
            _ => None,
        };
        add(
            &mut out,
            Column {
                name: n.column.clone(),
                kind: ColumnType::Vector(length),
            },
        );
    }
    let filter = match &step.action {
        TableAction::Get { filter, .. }
        | TableAction::Count { filter }
        | TableAction::Update { filter, .. }
        | TableAction::Delete { filter } => Some(filter),
        _ => None,
    };
    if let Some(Filter::Tests { tests, .. }) = filter {
        for test in tests {
            let kind = test
                .value
                .as_ref()
                .and_then(|t| t.value(env).ok())
                .map_or(ColumnType::Text, |v| kind_of_value(&v));
            add(
                &mut out,
                Column {
                    name: test.column.clone(),
                    kind,
                },
            );
        }
    }
    if let TableAction::Get { sort, .. } = &step.action {
        for (name, _) in sort {
            add(
                &mut out,
                Column {
                    name: name.clone(),
                    kind: ColumnType::Text,
                },
            );
        }
    }
    out
}

/// A table's columns in a few words: `name, company, total (number), embedding (vector)`.
pub fn said(columns: &[Column]) -> String {
    columns
        .iter()
        .map(|c| match c.kind {
            ColumnType::Text => c.name.clone(),
            other => format!("{} ({})", c.name, other.said()),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether a value written is an embedding step's vector: one formula alone, `steps.<an embed step>.embedding`.
fn embedding_of(tree: &Tree, embedders: &[String]) -> bool {
    let Tree::Template(t) = tree else {
        return false;
    };
    t.formula()
        .map(|f| f.split_whitespace().collect::<String>())
        .and_then(|f| {
            f.strip_prefix("steps.")?
                .strip_suffix(".embedding")
                .map(str::to_owned)
        })
        .is_some_and(|step| embedders.contains(&step))
}

/// A column added to `columns`: a new one at the end; one there already keeps its type, unless that is text and this
/// one's values say more - or this one is a vector, and that one only JSON or a vector of no length. The table's own
/// columns, names a table cannot have, and columns past the most are left out.
fn add(columns: &mut Vec<Column>, column: Column) {
    if SYSTEM_COLUMNS.contains(&column.name.as_str()) || name_problem(&column.name).is_some() {
        return;
    }
    if let Some(there) = columns.iter_mut().find(|c| c.name == column.name) {
        let more = matches!(
            (there.kind, column.kind),
            (ColumnType::Text, _) | (ColumnType::Json | ColumnType::Vector(None), ColumnType::Vector(_))
        );
        if more {
            there.kind = column.kind;
        }
    } else if columns.len() < MAX_COLUMNS {
        columns.push(column);
    }
}

fn kind_of_tree(tree: &Tree, env: &Env<'_>) -> ColumnType {
    match tree {
        Tree::Literal(j) => kind_of_json(j),
        Tree::Template(t) => t.value(env).map_or(ColumnType::Text, |v| kind_of_value(&v)),
        Tree::List(_) | Tree::Record(_) => ColumnType::Json,
    }
}

fn kind_of_json(j: &Json) -> ColumnType {
    match j {
        Json::Number(_) => ColumnType::Number,
        Json::Bool(_) => ColumnType::Boolean,
        Json::Array(_) | Json::Object(_) => ColumnType::Json,
        Json::Null | Json::String(_) => ColumnType::Text,
    }
}

fn kind_of_value(v: &Value) -> ColumnType {
    match v {
        Value::Number(_) | Value::BigNumber(_) => ColumnType::Number,
        Value::Bool(_) => ColumnType::Boolean,
        Value::Time(_) => ColumnType::DateTime,
        Value::Record(_) | Value::List(_) => ColumnType::Json,
        _ => ColumnType::Text,
    }
}

/// Each step of `steps`, and of their branches, loops, categories and agents' tools, handed to `each`.
pub(crate) fn walk(steps: &[Step], depth: usize, each: &mut dyn FnMut(&Step)) {
    if depth > MAX_DEPTH {
        return;
    }
    for step in steps {
        each(step);
        match &step.kind {
            Kind::If { then, otherwise, .. } => {
                walk(then, depth + 1, each);
                walk(otherwise, depth + 1, each);
            }
            Kind::ForEach { steps, .. } => walk(steps, depth + 1, each),
            Kind::Parallel(_) | Kind::Repeat(_) => {
                for held in step.kind.held() {
                    walk(held, depth + 1, each);
                }
            }
            Kind::Switch { cases, otherwise } => {
                for case in cases {
                    walk(&case.steps, depth + 1, each);
                }
                walk(otherwise, depth + 1, each);
            }
            Kind::Ai(ai) => {
                for route in ai.routes() {
                    walk(route, depth + 1, each);
                }
            }
            Kind::Agent(agent) => {
                for tool in &agent.tools {
                    // browser: the browse tool is no step
                    if let crate::agent::ToolKind::Step { step, .. } = &tool.does {
                        walk(std::slice::from_ref(step.as_ref()), depth + 1, each);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::model::Workflow;

    fn columns_of(w: &[Wanted], name: &str) -> Vec<(String, &'static str)> {
        w.iter()
            .find(|t| t.name == name)
            .unwrap()
            .columns
            .iter()
            .map(|c| (c.name.clone(), c.kind.name()))
            .collect()
    }

    #[test]
    fn the_tables_and_files_a_workflow_uses_come_with_the_columns_its_steps_give() {
        let w = Workflow::parse(
            r#"
format: 2
name: Leads
trigger: manual
steps:
  - name: save
    table: { name: leads, action: insert, row: { name: "{{ value.name }}", score: "{{ value.score }}", hot: false, id: 1 } }
  - name: sort
    if:
      when: value.score > 5
      then:
        - name: mark
          table: { name: leads, action: update, where: { email: "{{ value.email }}" }, set: { name: "x", seen: "{{ DateTimeValue(\"2026-11-27T09:00:00Z\") }}", tags: [a] } }
      else:
        - name: rate
          lookup: { file: /rates.csv, where: { code: "{{ value.code }}" } }
  - name: each
    for_each:
      items: value.items
      steps:
        - name: count
          table: { name: counts, action: get, sort: -total, limit: 5 }
        - name: again
          lookup: { file: /rates.csv, where: { code: x } }
"#,
        )
        .unwrap();
        let sample =
            Value::from_json(&serde_json::json!({ "name": "Ann", "score": 7, "email": "a@example.com" }));
        let env = Env::of(&sample);
        let found = tables(&w.steps, &env);
        assert_eq!(
            found.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["leads", "counts"]
        );
        assert_eq!(
            columns_of(&found, "leads"),
            [
                ("name".to_owned(), "text"),
                ("score".to_owned(), "number"),
                ("hot".to_owned(), "boolean"),
                ("seen".to_owned(), "datetime"),
                ("tags".to_owned(), "json"),
                ("email".to_owned(), "text"),
            ],
            "id is the table's own; a column given twice keeps one place"
        );
        assert_eq!(columns_of(&found, "counts"), [("total".to_owned(), "text")]);
        assert_eq!(files(&w.steps), ["/rates.csv"]);
        assert_eq!(
            said(&found[0].columns[..3]),
            "name, score (number), hot (boolean)"
        );
    }

    #[test]
    fn a_conversation_kept_in_a_data_table_wants_it_with_its_three_columns() {
        let w = Workflow::parse(
            r#"
format: 2
name: Requests
trigger: manual
steps:
  - name: report
    intake:
      key: "{{ value.from }}"
      message: "{{ value.text }}"
      store: { table: requests }
      fields: [{ name: unit, ask: Which unit? }]
  - name: elsewhere
    intake:
      key: "{{ value.from }}"
      message: "{{ value.text }}"
      store: { store: redis, credential: cache }
      fields: [{ name: unit, ask: Which unit? }]
"#,
        )
        .unwrap();
        let found = tables(&w.steps, &Env::of(&Value::Null));
        assert_eq!(
            found.len(),
            1,
            "a store of the workflow's own is not a data table"
        );
        assert_eq!(
            columns_of(&found, "requests"),
            [
                ("key".to_owned(), "text"),
                ("turns".to_owned(), "json"),
                ("forget_at".to_owned(), "datetime"),
            ]
        );
    }

    #[test]
    fn a_column_searched_by_meaning_or_written_with_an_embedding_is_a_vector() {
        let w = Workflow::parse(
            r#"
format: 2
name: Notes
trigger: manual
steps:
  - name: vector
    embed: { credential: model, input: "{{ value.text }}" }
  - name: keep
    table: { name: notes, action: insert, row: { text: "{{ value.text }}", embedding: "{{ steps.vector.embedding }}", raw: "{{ steps.other.embedding }}" } }
  - name: like
    table: { name: notes, action: get, nearest: { column: embedding, to: "{{ steps.vector.embedding }}" } }
  - name: asked
    table: { name: asked, action: get, nearest: { column: meaning, to: "{{ value.v }}" } }
  - name: json_first
    table: { name: kept, action: insert, row: { meaning: "{{ value.v }}" } }
  - name: then_searched
    table: { name: kept, action: get, nearest: { column: meaning, to: "{{ value.v }}" } }
"#,
        )
        .unwrap();
        let sample = Value::from_json(&serde_json::json!({ "text": "a note", "v": [0.5, 0.25, 0.125] }));
        let found = tables(&w.steps, &Env::of(&sample));
        // Written with the embed step's embedding: a vector; with another step's, what its value says (here none).
        assert_eq!(
            columns_of(&found, "notes"),
            [
                ("text".to_owned(), "text"),
                ("embedding".to_owned(), "vector"),
                ("raw".to_owned(), "text")
            ]
        );
        let length = |table: &str| found.iter().find(|t| t.name == table).unwrap().columns[0].kind;
        // As long as the vector the sample gives, when it gives one.
        assert_eq!(length("asked"), ColumnType::Vector(Some(3)));
        // A list written first reads as JSON; searched by meaning, it is a vector.
        assert_eq!(length("kept"), ColumnType::Vector(Some(3)));
        assert_eq!(said(&found[2].columns), "meaning (vector of 3)");
        // A test run's stand-in for the get alone.
        let Kind::Table(get) = &w.steps[2].kind else {
            panic!()
        };
        assert_eq!(columns(get, &Env::of(&sample))[0].kind, ColumnType::Vector(None));
    }

    #[test]
    fn a_table_a_category_or_an_agent_s_tool_uses_is_found_too() {
        let w = Workflow::parse(
            r#"
name: Sorted
trigger: manual
steps:
  - name: sort
    classify:
      credential: model
      text: "{{ value.text }}"
      categories:
        - name: sales
          steps:
            - name: keep
              table: { name: leads, action: insert, row: { text: "{{ value.text }}" } }
        - name: support
"#,
        )
        .unwrap();
        let found = tables(&w.steps, &Env::of(&Value::Null));
        assert_eq!(found.len(), 1);
        assert_eq!(columns_of(&found, "leads"), [("text".to_owned(), "text")]);
        // Text stays text when its value is missing: a column the sample does not give.
        let mut cols = vec![Column {
            name: "a".to_owned(),
            kind: ColumnType::Number,
        }];
        add(
            &mut cols,
            Column {
                name: "a".to_owned(),
                kind: ColumnType::Text,
            },
        );
        assert_eq!(cols[0].kind, ColumnType::Number);
    }

    #[test]
    fn a_data_table_an_agent_uses_as_a_tool_is_wanted_with_the_columns_the_tool_names() {
        let w = Workflow::parse(
            r#"
format: 2
name: Orders
trigger: manual
steps:
  - name: helper
    agent:
      credential: model
      input: "{{ value.text }}"
      tools:
        - name: orders
          description: The customer's orders.
          table: { name: orders, where: { customer_id: "{{ value.customer }}" }, columns: [order_no, status, id] }
        - name: notes
          description: Notes.
          table: { name: notes, actions: [upsert], key: [topic] }
"#,
        )
        .unwrap();
        let sample = Value::from_json(&serde_json::json!({ "customer": 7 }));
        let found = tables(&w.steps, &Env::of(&sample));
        assert_eq!(
            columns_of(&found, "orders"),
            [
                ("customer_id".to_owned(), "number"),
                ("order_no".to_owned(), "text"),
                ("status".to_owned(), "text"),
            ]
        );
        assert_eq!(columns_of(&found, "notes"), [("topic".to_owned(), "text")]);
    }
}
