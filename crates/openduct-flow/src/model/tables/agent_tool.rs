// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a data table as an agent's tool ([`crate::agent::table_tool`]): `table:` among an agent's tools, naming
//! the actions the model may use (`actions`, `get` alone unless it says) - where a table step names one `action`, and
//! is a step tool as before, its arguments the workflow's own.
//!
//! ```yaml
//! - name: orders
//!   description: The asking customer's orders.
//!   table: { name: orders, actions: [get, count], where: { customer_id: "{{ value.customer_id }}" }, max_rows: 5 }
//! ```

use serde_json::{Map, Value as Json, json};

use super::super::{Reader, text};
use super::{column_name, count, names};
use crate::agent::table_tool::{Action, DEFAULT_ROWS, MAX_NAME, MAX_ROWS, TableToolDef};
use crate::agent::{ToolDef, ToolKind, ToolSpec};
use crate::tables::{SYSTEM_COLUMNS, name_problem};

const SETTINGS: &[&str] = &["name", "actions", "where", "match", "columns", "max_rows", "key"];

/// The names a scope may not read: what the model gives a tool (`args`), and a conversation handed over (`handed`).
const THE_MODEL_S: [&str; 2] = ["args", "handed"];

/// Whether an agent's tool `table` is a table the model uses itself: it names the actions the model may use, or none,
/// rather than one action of a table step.
pub(crate) fn is_direct(body: Option<&Json>) -> bool {
    body.and_then(Json::as_object)
        .is_some_and(|b| !b.contains_key("action"))
}

impl Reader {
    /// An agent's tool that is a data table the model uses itself: its `name`, its `description` and its `table`.
    pub(in crate::model) fn table_tool(
        &self,
        t: &Map<String, Json>,
        name: &str,
        description: &str,
        at: &str,
    ) -> Result<ToolDef, String> {
        for (setting, why) in [
            (
                "parameters",
                "a data table's tool takes arguments made from the table's columns",
            ),
            ("retry", "a call to a data table is not tried again"),
        ] {
            if t.contains_key(setting) {
                return Err(format!("{at}.{setting}: {why}"));
            }
        }
        if name.len() > MAX_NAME {
            return Err(format!(
                "{at}.name: at most {MAX_NAME} characters for a data table's tool, so that each action's name \
                 ({name}_upsert) stays within 64"
            ));
        }
        let at = format!("{at}.table");
        let s = t.get("table").and_then(Json::as_object).ok_or_else(|| {
            format!("{at}: the table's name and the actions the model may use, as {{name: orders, actions: [get]}}")
        })?;
        if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{at}.{k}: not a setting of a data table's tool ({})",
                SETTINGS.join(", ")
            ));
        }
        let table = text(s.get("name")).ok_or_else(|| format!("{at}.name: the table's name"))?;
        if let Some(why) = name_problem(table) {
            return Err(format!("{at}.name: {why}"));
        }
        let actions = match s.get("actions") {
            None | Some(Json::Null) => vec![Action::Get],
            Some(v) => {
                let mut actions = Vec::new();
                for listed in names(v, &format!("{at}.actions"))? {
                    let action = Action::parse(&listed).ok_or_else(|| {
                        format!("{at}.actions: get, count, insert, update, upsert or delete, not {listed:?}")
                    })?;
                    if !actions.contains(&action) {
                        actions.push(action);
                    }
                }
                actions
            }
        };
        // The rows it reaches are the workflow's to say: worked out from the run's values, never the model's.
        if let Some(read) = model_s_read(s.get("where")) {
            return Err(format!(
                "{at}.where: the rows the tool reaches are the workflow's to say, never the model's - so it does \
                 not read {read}"
            ));
        }
        let scope = self.filter(s, false, &at)?;
        let columns = match s.get("columns") {
            None | Some(Json::Null) => None,
            Some(v) => Some(
                names(v, &format!("{at}.columns"))?
                    .into_iter()
                    .map(|c| {
                        if SYSTEM_COLUMNS.contains(&c.as_str()) {
                            Ok(c)
                        } else {
                            column_name(&c, &format!("{at}.columns"))
                        }
                    })
                    .collect::<Result<Vec<_>, String>>()?,
            ),
        };
        let max_rows = count(
            s.get("max_rows"),
            &format!("{at}.max_rows"),
            DEFAULT_ROWS,
            MAX_ROWS,
        )?;
        if max_rows == 0 {
            return Err(format!("{at}.max_rows: a whole number, 1 to {MAX_ROWS}"));
        }
        let key = match s.get("key") {
            None | Some(Json::Null) => Vec::new(),
            Some(_) if !actions.contains(&Action::Upsert) => {
                return Err(format!(
                    "{at}.key: the columns an upsert finds its row by - and upsert is not among its actions"
                ));
            }
            Some(v) => names(v, &format!("{at}.key"))?
                .into_iter()
                .map(|k| column_name(&k, &format!("{at}.key")))
                .collect::<Result<Vec<_>, String>>()?,
        };
        let def = TableToolDef {
            table: table.to_owned(),
            actions,
            scope,
            columns,
            max_rows,
            key,
        };
        if def.actions.contains(&Action::Upsert) {
            if def.key.is_empty() {
                return Err(format!(
                    "{at}.key: the column (or columns) an upsert finds its row by, as order_no"
                ));
            }
            // A key column the model cannot give is one the scope gives.
            if let (Some(seen), Some(hidden)) = (
                &def.columns,
                def.key.iter().find(|k| {
                    !def.filled().contains(&k.as_str()) && def.columns.iter().flatten().all(|c| c != *k)
                }),
            ) {
                return Err(format!(
                    "{at}.key: {hidden} is not among the columns the model sees ({}) - list it in columns",
                    seen.join(", ")
                ));
            }
        }
        if let Some(system) = def.key.iter().find(|k| SYSTEM_COLUMNS.contains(&k.as_str())) {
            return Err(format!("{at}.key: {system} is kept by the table itself"));
        }
        Ok(ToolDef {
            spec: ToolSpec {
                name: name.to_owned(),
                description: description.to_owned(),
                parameters: json!({ "type": "object", "properties": {} }),
            },
            does: ToolKind::Table(Box::new(def)),
            handoff: false,
        })
    }
}

/// The first of the model's names (`args`, `handed`) a scope's formulas read: in the condition it is when it is one,
/// else in the `{{ }}` of its values. A name alone - `value.args` is a field of the run's value.
fn model_s_read(scope: Option<&Json>) -> Option<&'static str> {
    let mut formulas: Vec<&str> = Vec::new();
    let mut todo: Vec<&Json> = Vec::new();
    match scope {
        Some(Json::String(condition)) => formulas.push(condition),
        Some(other) => todo.push(other),
        None => {}
    }
    while let Some(v) = todo.pop() {
        match v {
            Json::String(s) => formulas.extend(
                s.split("{{")
                    .skip(1)
                    .map(|part| part.split("}}").next().unwrap_or(part)),
            ),
            Json::Array(items) => todo.extend(items),
            Json::Object(fields) => todo.extend(fields.values()),
            _ => {}
        }
    }
    formulas.into_iter().find_map(reads_the_model_s)
}

fn reads_the_model_s(formula: &str) -> Option<&'static str> {
    let (mut prev, mut before) = (' ', ' ');
    let mut word = String::new();
    for c in formula.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphanumeric() || c == '_' {
            if word.is_empty() {
                before = prev;
            }
            word.push(c);
        } else {
            if before != '.'
                && let Some(name) = THE_MODEL_S.into_iter().find(|n| *n == word)
            {
                return Some(name);
            }
            word.clear();
        }
        prev = c;
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use crate::agent::table_tool::Action;
    use crate::agent::{ToolKind, table_tool::TableToolDef};
    use crate::model::{Kind, Workflow};

    fn agent(tool: &str, more: &str) -> Result<crate::agent::Agent, String> {
        let yaml = format!(
            "format: 2\nname: a\nsteps:\n  - name: helper\n    agent:\n      credential: model\n      input: \
             '{{{{ value.text }}}}'\n      tools:\n        - {tool}\n{more}"
        );
        Workflow::parse(&yaml).map(|w| match w.steps.into_iter().next().unwrap().kind {
            Kind::Agent(a) => *a,
            _ => panic!("not an agent"),
        })
    }

    fn def(a: &crate::agent::Agent) -> &TableToolDef {
        match &a.tools[0].does {
            ToolKind::Table(def) => def,
            _ => panic!("not a table tool"),
        }
    }

    const ORDERS: &str = "{ name: orders, description: The customer's orders., table: { name: orders, where: { \
                          customer_id: '{{ value.customer_id }}' } } }";

    #[test]
    fn a_table_tool_reads_only_unless_it_says_and_a_table_step_is_a_step_tool_as_before() {
        let a = agent(ORDERS, "").unwrap();
        let d = def(&a);
        assert_eq!(
            (d.table.as_str(), d.actions.as_slice(), d.max_rows),
            ("orders", &[Action::Get][..], 10)
        );
        assert_eq!(d.filled(), ["customer_id"]);
        let step = agent(
            "{ name: find, description: x, parameters: { type: object, properties: { id: { type: string } } }, \
             table: { name: orders, action: get, where: { id: '{{ args.id }}' } } }",
            "",
        )
        .unwrap();
        assert!(matches!(step.tools[0].does, ToolKind::Step { .. }));
        let all = agent(
            "{ name: notes, description: x, table: { name: notes, actions: [get, insert, upsert], key: [topic], \
             columns: [topic, body, created_at], max_rows: 3 } }",
            "      allow: [notes]\n      approve: [notes]\n",
        )
        .unwrap();
        let d = def(&all);
        assert_eq!(d.key, ["topic"]);
        assert_eq!(d.columns.as_deref().unwrap(), ["topic", "body", "created_at"]);
        assert_eq!(
            all.allow.as_deref().unwrap(),
            ["notes_get", "notes_insert", "notes_upsert"]
        );
        assert_eq!(all.approve, ["notes_insert", "notes_upsert"], "its writes only");
        let one = agent(ORDERS, "      allow: [orders_get]\n").unwrap();
        assert_eq!(one.allow.as_deref().unwrap(), ["orders_get"]);
    }

    #[test]
    fn a_table_tool_s_mistakes_say_where_they_are() {
        for (tool, more, said) in [
            (
                "{ name: t, description: x, table: { name: t, actions: [find] } }",
                "",
                "actions: get, count, insert, update, upsert or delete, not \"find\"",
            ),
            (
                "{ name: t, description: x, table: { name: t, actions: [upsert] } }",
                "",
                "key: the column (or columns) an upsert finds its row by",
            ),
            (
                "{ name: t, description: x, table: { name: t, key: email } }",
                "",
                "upsert is not among its actions",
            ),
            (
                "{ name: t, description: x, table: { name: t, max_rows: 500 } }",
                "",
                "max_rows: a whole number, at most 100",
            ),
            (
                "{ name: t, description: x, table: { name: t, max_rows: 0 } }",
                "",
                "max_rows: a whole number, 1 to 100",
            ),
            (
                "{ name: t, description: x, table: { name: t, columns: ['a b'] } }",
                "",
                "columns: a column",
            ),
            (
                "{ name: t, description: x, parameters: { type: object }, table: { name: t } }",
                "",
                "made from the table's columns",
            ),
            (
                "{ name: t, description: x, retry: { attempts: 2 }, table: { name: t } }",
                "",
                "not tried again",
            ),
            (
                "{ name: t, description: x, table: { name: t, sort: id } }",
                "",
                "sort: not a setting of a data table's tool",
            ),
            (
                "{ name: t, description: x, table: { name: t, actions: [get], key: [id], columns: [a] } }",
                "",
                "upsert is not among its actions",
            ),
            (
                "{ name: t, description: x, table: { name: t, actions: [upsert], key: [email], columns: [name] } }",
                "",
                "email is not among the columns the model sees",
            ),
            (
                "{ name: t, description: x, table: { name: t, actions: [upsert], key: [id] } }",
                "",
                "key: id is kept by the table itself",
            ),
            (ORDERS, "      approve: [orders]\n", "orders only reads"),
            (
                ORDERS,
                "      approve: [orders_insert]\n",
                "\"orders_insert\" is not one of its tools",
            ),
            (
                &format!(
                    "{ORDERS}\n        - {{ name: orders_get, description: x, javascript: 'return 1' }}"
                ),
                "",
                "two tools are offered to the model as \"orders_get\"",
            ),
            (
                &format!(
                    "{{ name: {}, description: x, table: {{ name: t }} }}",
                    "n".repeat(58)
                ),
                "",
                "at most 57 characters",
            ),
        ] {
            let e = agent(tool, more).unwrap_err();
            assert!(e.contains(said), "{tool} {more}: {e}");
        }
    }

    #[test]
    fn the_scope_never_reads_what_the_model_gives() {
        for scope in [
            "{ customer_id: '{{ args.customer }}' }",
            "'{{ row.owner = handed.message }}'",
            "[{ column: customer_id, op: '=', value: '{{ Upper(args.id) }}' }]",
        ] {
            let e = agent(
                &format!("{{ name: t, description: x, table: {{ name: t, where: {scope} }} }}"),
                "",
            )
            .unwrap_err();
            assert!(e.contains("never the model's"), "{scope}: {e}");
        }
        // A field of the run's value that happens to be called so is the run's own.
        assert!(
            agent(
                "{ name: t, description: x, table: { name: t, where: { customer_id: '{{ value.args }}' } } }",
                ""
            )
            .is_ok()
        );
    }
}
