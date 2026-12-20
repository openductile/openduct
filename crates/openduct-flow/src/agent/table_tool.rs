// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A data table as an agent's tool: the model reads and writes one of the workspace's tables itself, within what the
//! workflow lets it. Read with the workflow (`model/tables/agent_tool.rs`); opened when the agent's run starts, and
//! its calls made (`run/tables/agent_tool.rs`).
//!
//! ```yaml
//! tools:
//!   - name: orders
//!     description: The asking customer's orders.
//!     table:
//!       name: orders
//!       actions: [get, count]                              # get alone unless it says: it only reads
//!       where: { customer_id: "{{ value.customer_id }}" }  # the rows it reaches: the workflow's, never the model's
//!       columns: [order_no, status, total, placed_at]      # the columns the model sees; the others are hidden
//!       max_rows: 10                                       # the most rows one call gives or changes
//! ```
//!
//! - **Each action is a tool of its own**, named after the tool and the action (`orders_get`, `orders_insert`), so
//!   `allow` and `approve` name each - or name the tool itself: every action of it for `allow`, those that write for
//!   `approve`.
//! - **Its arguments are made from the table's typed columns** when the run starts: a condition, a sort and a row name
//!   only the columns the model sees, each with its type, and no other is taken - so the model cannot make a column
//!   up, or reach one the workflow hides.
//! - **The scope** (`where`, written as a table step's) is worked out from the run's own values when the run starts -
//!   never from what the model gives - and holds for every call beside the model's own conditions: a read finds only
//!   rows inside it; a write changes only rows inside it, gives a new row the values its `column = value` parts say,
//!   and is refused, writing nothing, when a row it would write is outside it.

use std::collections::HashSet;

use serde_json::{Map, Value as Json, json};

use super::{ToolDef, ToolKind, ToolSpec};
use crate::model::tables::{Filter, Op};
use crate::tables::{ColumnType, SYSTEM_COLUMNS};

/// The rows one call gives, or changes, unless the tool says.
pub const DEFAULT_ROWS: usize = 10;
/// The most rows one call gives, or changes.
pub const MAX_ROWS: usize = 100;
/// The longest name of a table tool: each action's name (`<name>_upsert`) stays within the 64 characters a model
/// takes.
pub const MAX_NAME: usize = 57;
/// The most conditions the model gives one call.
pub const MAX_CONDITIONS: usize = 20;
/// The comparisons a condition makes, as a table step's.
const OPS: [&str; 11] = [
    "=",
    "!=",
    "<",
    "<=",
    ">",
    ">=",
    "contains",
    "starts_with",
    "ends_with",
    "empty",
    "not_empty",
];

/// What the model may do with the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Get,
    Count,
    Insert,
    Update,
    Upsert,
    Delete,
}

impl Action {
    pub const ALL: [Self; 6] = [
        Self::Get,
        Self::Count,
        Self::Insert,
        Self::Update,
        Self::Upsert,
        Self::Delete,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Count => "count",
            Self::Insert => "insert",
            Self::Update => "update",
            Self::Upsert => "upsert",
            Self::Delete => "delete",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name)
    }

    /// Whether it changes the table.
    pub const fn writes(self) -> bool {
        !matches!(self, Self::Get | Self::Count)
    }
}

/// A data table the model uses itself, as the workflow says.
#[derive(Debug, Clone)]
pub struct TableToolDef {
    /// The table, by name.
    pub table: String,
    /// What the model may do with it: each a tool of its own.
    pub actions: Vec<Action>,
    /// The rows it reaches, worked out from the run's values when the run starts: every row, when it says none.
    pub scope: Filter,
    /// The columns the model sees, beside `id`; none: every column, `created_at` and `updated_at` too.
    pub columns: Option<Vec<String>>,
    /// The most rows one call gives, or changes.
    pub max_rows: usize,
    /// The columns an upsert finds its row by.
    pub key: Vec<String>,
}

impl TableToolDef {
    /// The columns the scope gives a new row: those it says are equal to a value, when every part of it must hold.
    pub fn filled(&self) -> Vec<&str> {
        match &self.scope {
            Filter::Tests { any: false, tests } => tests
                .iter()
                .filter(|t| t.op == Op::Equal)
                .map(|t| t.column.as_str())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The columns the scope compares.
    pub fn scoped(&self) -> Vec<&str> {
        match &self.scope {
            Filter::Tests { tests, .. } => tests.iter().map(|t| t.column.as_str()).collect(),
            _ => Vec::new(),
        }
    }
}

/// The name the model is offered `action` of the table tool `tool` by.
pub fn action_name(tool: &str, action: Action) -> String {
    format!("{tool}_{}", action.name())
}

/// The names `tool` is offered to a model by: a table tool's, one for each of its actions; another's, its own.
pub(crate) fn offered(tool: &ToolDef) -> Vec<String> {
    match &tool.does {
        ToolKind::Table(def) => def
            .actions
            .iter()
            .map(|a| action_name(&tool.spec.name, *a))
            .collect(),
        ToolKind::Devices(_) => vec![
            super::kits::devices::LIST.to_owned(),
            super::kits::devices::CALL.to_owned(),
        ],
        _ => vec![tool.spec.name.clone()],
    }
}

/// Whether `allow` or `approve` may name `tool` by `name`: a name it is offered by, or a table tool's own.
pub(crate) fn named(tool: &ToolDef, name: &str) -> bool {
    tool.spec.name == name || offered(tool).iter().any(|n| n == name)
}

/// `names` - allow's, or approve's (`writes`) - with each table tool's own name standing for its actions: every one
/// of them, or those that write.
pub(crate) fn expanded(
    names: Vec<String>,
    tools: &[ToolDef],
    writes: bool,
    at: &str,
) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::with_capacity(names.len());
    for name in names {
        let meant = match tools.iter().find(|t| t.spec.name == name).map(|t| &t.does) {
            Some(ToolKind::Table(def)) => {
                let meant: Vec<String> = def
                    .actions
                    .iter()
                    .filter(|a| !writes || a.writes())
                    .map(|a| action_name(&name, *a))
                    .collect();
                if meant.is_empty() {
                    return Err(format!(
                        "{at}: {name} only reads - a person approves the calls that change its table, and it makes \
                         none"
                    ));
                }
                meant
            }
            _ => vec![name],
        };
        for name in meant {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    Ok(out)
}

/// Whether each name the model is offered a tool by is one tool's: a table tool's actions' names among them.
pub(crate) fn check_names(tools: &[ToolDef], at: &str) -> Result<(), String> {
    let mut seen = HashSet::new();
    for tool in tools {
        for name in offered(tool).into_iter().filter(|n| !n.is_empty()) {
            if !seen.insert(name.clone()) {
                return Err(format!(
                    "{at}.tools: two tools are offered to the model as {name:?} - a data table's tool is offered as \
                     its name and each action's (as {name}): name one of them otherwise"
                ));
            }
        }
    }
    Ok(())
}

/// Whether an agent uses a data table as a tool.
pub fn uses_tables(agent: &super::Agent) -> bool {
    agent.tools.iter().any(|t| matches!(t.does, ToolKind::Table(_)))
}

/// A column's type in a few words, for the model.
fn said(kind: ColumnType) -> &'static str {
    match kind {
        ColumnType::Text => "text",
        ColumnType::Number => "number",
        ColumnType::Boolean => "true or false",
        ColumnType::DateTime => "date and time",
        ColumnType::Json => "any JSON",
        ColumnType::Vector(_) => "a vector (a list of numbers)",
    }
}

/// The schema of one column's value in a row the model gives: of its column's type, or null to empty it.
fn value_schema(kind: ColumnType) -> Json {
    match kind {
        ColumnType::Text => json!({ "type": ["string", "null"] }),
        ColumnType::Number => json!({ "type": ["number", "null"] }),
        ColumnType::Boolean => json!({ "type": ["boolean", "null"] }),
        ColumnType::DateTime => {
            json!({ "type": ["string", "null"], "description": "A date and time, as ISO 8601 (2026-12-13T09:30:00Z)" })
        }
        ColumnType::Json => json!({ "description": "Any JSON value" }),
        ColumnType::Vector(Some(d)) => {
            json!({ "type": ["array", "null"], "items": { "type": "number" }, "minItems": d, "maxItems": d })
        }
        ColumnType::Vector(None) => json!({ "type": ["array", "null"], "items": { "type": "number" } }),
    }
}

/// What the model is told of one action of a table tool: its name, what it does, and the schema of its arguments,
/// made from the columns it sees (`visible`: `id` first, each with its type). `loose`: the table's columns are not
/// known - a test run's stand-in for a table not made yet - and any is taken.
pub(crate) fn spec(
    tool: &ToolSpec,
    def: &TableToolDef,
    action: Action,
    visible: &[(String, ColumnType)],
    loose: bool,
) -> ToolSpec {
    let names: Vec<&str> = visible.iter().map(|(n, _)| n.as_str()).collect();
    let listed: Vec<String> = visible
        .iter()
        .map(|(n, k)| format!("{n} ({})", said(*k)))
        .collect();
    let column = if loose {
        json!({ "type": "string", "description": "A column of the table" })
    } else {
        json!({ "type": "string", "enum": names, "description": format!("The column: {}", listed.join(", ")) })
    };
    let condition = json!({
        "type": "object",
        "properties": {
            "column": column,
            "op": { "type": "string", "enum": OPS },
            "value": {
                "type": ["string", "number", "boolean", "null"],
                "description": "What the column is compared with, as the column's type (a date and time as ISO \
                                8601); none for empty and not_empty. contains, starts_with and ends_with take text, \
                                whatever the letters' case",
            },
        },
        "required": ["column", "op"],
        "additionalProperties": false,
    });
    let conditions = |needed: bool| {
        let mut w = json!({
            "type": "array",
            "items": condition,
            "maxItems": MAX_CONDITIONS,
            "description": "Conditions: every one holds for each row meant",
        });
        if needed {
            crate::apps::put(&mut w, "minItems", json!(1));
        }
        w
    };
    let writable: Vec<&(String, ColumnType)> = visible
        .iter()
        .filter(|(n, _)| !SYSTEM_COLUMNS.contains(&n.as_str()))
        .collect();
    let row = |required: &[&str], said: &str| {
        if loose {
            return json!({ "type": "object", "description": said });
        }
        let properties: Map<String, Json> = writable
            .iter()
            .map(|(n, k)| (n.clone(), value_schema(*k)))
            .collect();
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
            "description": said,
        })
    };
    let n = def.max_rows;
    let (what, properties, required): (String, Json, Vec<&str>) = match action {
        Action::Get => (
            format!(
                "Finds rows: those every condition holds for (every row, with none), at most {n} a call, sorted as \
                 asked. Its answer's more is true when more rows match: ask again with offset."
            ),
            json!({
                "where": conditions(false),
                "sort": if loose { json!({ "type": "string" }) } else { json!({ "type": "string", "enum": names }) },
                "descending": { "type": "boolean", "description": "Highest, or latest, first" },
                "limit": { "type": "integer", "minimum": 1, "maximum": n },
                "offset": { "type": "integer", "minimum": 0, "maximum": crate::tables::MAX_ROWS },
            }),
            Vec::new(),
        ),
        Action::Count => (
            "Counts the rows every condition holds for (every row, with none).".to_owned(),
            json!({ "where": conditions(false) }),
            Vec::new(),
        ),
        Action::Insert => (
            "Adds one row: its values by column.".to_owned(),
            json!({ "row": row(&[], "The new row's values, by column") }),
            vec!["row"],
        ),
        Action::Update => (
            format!(
                "Changes the rows every condition holds for: each column in set is given its value. At most {n} rows \
                 a call."
            ),
            json!({ "where": conditions(true), "set": row(&[], "The columns to change, and their new values") }),
            vec!["where", "set"],
        ),
        Action::Upsert => {
            let filled = def.filled();
            let given: Vec<&str> = def
                .key
                .iter()
                .map(String::as_str)
                .filter(|k| !filled.contains(k))
                .collect();
            (
                format!(
                    "Adds one row - or, where a row has the same {}, changes that row.",
                    def.key.join(" and ")
                ),
                json!({ "row": row(&given, "The row's values, by column") }),
                vec!["row"],
            )
        }
        Action::Delete => (
            format!("Deletes the rows every condition holds for: at most {n} a call."),
            json!({ "where": conditions(true) }),
            vec!["where"],
        ),
    };
    ToolSpec {
        name: action_name(&tool.name, action),
        description: format!("{} {what}", tool.description.trim_end()),
        parameters: json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn def(actions: &[Action]) -> TableToolDef {
        TableToolDef {
            table: "orders".to_owned(),
            actions: actions.to_vec(),
            scope: Filter::All,
            columns: None,
            max_rows: 10,
            key: vec!["order_no".to_owned()],
        }
    }

    fn visible() -> Vec<(String, ColumnType)> {
        [
            ("id", ColumnType::Number),
            ("order_no", ColumnType::Text),
            ("total", ColumnType::Number),
            ("paid", ColumnType::Boolean),
            ("placed_at", ColumnType::DateTime),
            ("lines", ColumnType::Json),
            ("created_at", ColumnType::DateTime),
        ]
        .into_iter()
        .map(|(n, k)| (n.to_owned(), k))
        .collect()
    }

    fn spec_of(action: Action) -> ToolSpec {
        let tool = ToolSpec {
            name: "orders".to_owned(),
            description: "The shop's orders.".to_owned(),
            parameters: json!({}),
        };
        spec(&tool, &def(&Action::ALL), action, &visible(), false)
    }

    #[test]
    fn each_action_is_offered_by_its_own_name_with_arguments_made_from_the_typed_columns() {
        let insert = spec_of(Action::Insert);
        assert_eq!(insert.name, "orders_insert");
        assert!(insert.description.starts_with("The shop's orders. Adds one row"));
        let row = &insert.parameters["properties"]["row"];
        assert_eq!(row["additionalProperties"], false, "no column made up");
        assert_eq!(row["properties"]["order_no"]["type"], json!(["string", "null"]));
        assert_eq!(row["properties"]["total"]["type"], json!(["number", "null"]));
        assert_eq!(row["properties"]["paid"]["type"], json!(["boolean", "null"]));
        assert_eq!(row["properties"]["placed_at"]["type"], json!(["string", "null"]));
        assert!(row["properties"]["lines"].get("type").is_none(), "any JSON");
        // The table's own columns are read, never written.
        for own in ["id", "created_at"] {
            assert!(row["properties"].get(own).is_none(), "{own}");
        }
        let get = spec_of(Action::Get);
        let column = &get.parameters["properties"]["where"]["items"]["properties"]["column"];
        assert_eq!(
            column["enum"],
            json!([
                "id",
                "order_no",
                "total",
                "paid",
                "placed_at",
                "lines",
                "created_at"
            ])
        );
        assert!(
            column["description"]
                .as_str()
                .unwrap()
                .contains("total (number), paid (true or false), placed_at (date and time)")
        );
        assert_eq!(get.parameters["properties"]["limit"]["maximum"], 10);
        assert_eq!(get.parameters["additionalProperties"], false);
        // Every schema is one OpenDuct reads, and checks.
        for action in Action::ALL {
            let s = spec_of(action);
            crate::agent::check_schema(&s.parameters, "test").unwrap();
        }
        // A change of rows needs which rows; an upsert, its key.
        let update = spec_of(Action::Update);
        assert_eq!(update.parameters["required"], json!(["where", "set"]));
        assert_eq!(update.parameters["properties"]["where"]["minItems"], 1);
        let upsert = spec_of(Action::Upsert);
        assert_eq!(
            upsert.parameters["properties"]["row"]["required"],
            json!(["order_no"])
        );
        assert!(upsert.description.contains("the same order_no"));
    }

    #[test]
    fn a_made_up_column_and_a_hidden_one_do_not_fit_the_schema() {
        let insert = spec_of(Action::Insert);
        let problems = super::super::schema::problems(
            &json!({ "row": { "order_no": "A-1", "nickname": "x" } }),
            &insert.parameters,
        );
        assert!(problems.iter().any(|p| p.contains("nickname")), "{problems:?}");
        let get = spec_of(Action::Get);
        let problems = super::super::schema::problems(
            &json!({ "where": [{ "column": "customer_id", "op": "=", "value": "c-2" }] }),
            &get.parameters,
        );
        assert!(!problems.is_empty(), "a column it does not see");
        let problems =
            super::super::schema::problems(&json!({ "row": { "total": "twelve" } }), &insert.parameters);
        assert!(!problems.is_empty(), "a value not of its column's type");
    }

    #[test]
    fn allow_and_approve_name_a_table_tool_by_its_own_name_or_its_actions() {
        let tool = ToolDef {
            spec: ToolSpec {
                name: "orders".to_owned(),
                description: "x".to_owned(),
                parameters: json!({}),
            },
            does: ToolKind::Table(Box::new(def(&[Action::Get, Action::Insert, Action::Delete]))),
            handoff: false,
        };
        let tools = [tool];
        assert_eq!(
            offered(&tools[0]),
            ["orders_get", "orders_insert", "orders_delete"]
        );
        assert!(named(&tools[0], "orders") && named(&tools[0], "orders_get"));
        assert!(!named(&tools[0], "orders_update"));
        let all = expanded(vec!["orders".to_owned()], &tools, false, "allow").unwrap();
        assert_eq!(all, ["orders_get", "orders_insert", "orders_delete"]);
        let writes = expanded(vec!["orders".to_owned()], &tools, true, "approve").unwrap();
        assert_eq!(writes, ["orders_insert", "orders_delete"]);
        let one = expanded(vec!["orders_get".to_owned()], &tools, true, "approve").unwrap();
        assert_eq!(one, ["orders_get"]);
        let reads = [ToolDef {
            does: ToolKind::Table(Box::new(def(&[Action::Get]))),
            ..tools[0].clone()
        }];
        assert!(
            expanded(vec!["orders".to_owned()], &reads, true, "approve")
                .unwrap_err()
                .contains("only reads")
        );
    }
}
