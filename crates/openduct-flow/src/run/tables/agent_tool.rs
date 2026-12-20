// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A data table an agent's model reads and writes itself, in a run ([`crate::agent::table_tool`]).
//!
//! When the run starts the table is read, for the columns each action's arguments are made from, and the scope is
//! worked out from the run's own values: `value`, `steps`, `trigger` - never `args`, what a model gives, even when the
//! agent is itself another agent's tool. Each call then finds the rows inside the scope that every condition of the
//! model's holds for. A write is worked out while the table's turn is held, from the rows as they are then, and is
//! refused whole - nothing written - when it would change more rows than the tool's most, or a row it would write is
//! outside the scope. A test run or a preview works a write out and shows it, writing nothing, as a table step does.

use std::sync::Arc;

use openduct_expr::{Compiled, Env, Record, Value};
use rust_decimal::prelude::ToPrimitive;

use super::{Ready, compare, empty, holds, not_written, number, sort_rows, typed};
use crate::agent::table_tool::{Action, MAX_CONDITIONS, TableToolDef, spec};
use crate::agent::{Pending, Tool, ToolSpec};
use crate::model::tables::{Filter, Op};
use crate::run::Effects;
use crate::tables::{
    Access, Changes, Column, ColumnType, Plan, Row, SYSTEM_COLUMNS, TableData, check_changes, coerce, now_ms,
    row_values,
};

/// The names a scope is worked out without: what a model gives a tool, and a conversation handed over.
const THE_MODEL_S: [&str; 2] = ["args", "handed"];

/// What a write that would leave the scope is answered with.
const OUTSIDE: &str =
    "refused: a row it would write is outside the rows this tool may change - nothing was written";

/// A table tool's scope, worked out when the run starts.
enum Scope {
    All,
    /// Columns compared with values: every comparison holds, or (`any`) one does.
    Tests {
        any: bool,
        tests: Vec<(String, Op, Value)>,
    },
    /// A condition over `row`, worked out for each row with the run's values.
    Formula(Compiled),
    /// A value the scope compares a column with is empty in this run: the tool reaches no row.
    Empty(String),
}

/// The scope made ready for one table as it is: each comparison's value of its column's type.
enum Bounds<'s> {
    All,
    Tests { any: bool, tests: Vec<Ready> },
    Formula(&'s Compiled),
    Nothing,
}

/// One data table tool, opened for a run.
pub(in crate::run) struct OpenTable<'r> {
    access: Access<'r>,
    tool: &'r ToolSpec,
    def: &'r TableToolDef,
    /// A test run's empty stand-in for a table not made yet: read, never written.
    stand_in: Option<Arc<TableData>>,
    /// The columns the model sees, `id` first, each with its type; with `loose`, any column is taken.
    visible: Vec<(String, ColumnType)>,
    loose: bool,
    scope: Scope,
    /// What the scope's condition reads besides `row`: the run's values.
    value: Value,
    message: Value,
    names: Vec<(String, Value)>,
}

impl<'r> OpenTable<'r> {
    /// The tool `def`, its table read now and its scope worked out from `env` - the model's names left out.
    pub(in crate::run) async fn open(
        effects: &'r dyn Effects,
        tool: &'r ToolSpec,
        def: &'r TableToolDef,
        env: &Env<'_>,
    ) -> Result<Self, String> {
        let at = &tool.name;
        crate::keep_values::needed_for("a data table")?; // Keep nothing
        let access = effects.tables();
        let found = match access {
            Access::Read(t) | Access::Write(t) => match t.read(&def.table).await {
                Ok(data) => Some(data),
                // A test run: a table not made yet is an empty one, every column it names taken.
                Err(_) if effects.samples() && !t.has(&def.table).await.unwrap_or(true) => None,
                Err(e) => return Err(format!("{at}: {e}")),
            },
            // A run that reaches no tables, as a table step's: an empty one, read and never written.
            Access::None => None,
        };
        let (data, stand_in) = match found {
            Some(data) => (data, None),
            None => {
                let made = Arc::new(stand_in(def));
                (Arc::clone(&made), Some(made))
            }
        };
        let loose = stand_in.is_some() && def.columns.is_none();
        let mut visible = vec![("id".to_owned(), ColumnType::Number)];
        match &def.columns {
            Some(named) => {
                for name in named.iter().filter(|n| *n != "id") {
                    let kind = data.readable(name).map_err(|e| format!("{at}: columns: {e}"))?;
                    visible.push((name.clone(), kind));
                }
            }
            None => {
                visible.extend(data.columns.iter().map(|c| (c.name.clone(), c.kind)));
                visible.extend(["created_at", "updated_at"].map(|c| (c.to_owned(), ColumnType::DateTime)));
            }
        }
        for column in def.scoped() {
            data.readable(column).map_err(|e| format!("{at}: where: {e}"))?;
        }
        for column in &def.key {
            data.column(column).map_err(|e| format!("{at}: key: {e}"))?;
        }
        let names: Vec<(String, Value)> = env
            .names
            .iter()
            .filter(|(n, _)| !THE_MODEL_S.contains(&n.as_str()))
            .cloned()
            .collect();
        let own = Env {
            value: env.value,
            message: env.message,
            names: &names,
        };
        let scope = scope(&def.scope, &own).map_err(|e| format!("{at}: {e}"))?;
        Ok(Self {
            access,
            tool,
            def,
            stand_in,
            visible,
            loose,
            scope,
            value: env.value.clone(),
            message: env.message.clone(),
            names,
        })
    }

    /// Its tools: one for each action the model may use, offered by its own name.
    pub(in crate::run) fn tools(&self) -> Vec<TableActionTool<'_, 'r>> {
        self.def
            .actions
            .iter()
            .map(|action| TableActionTool {
                table: self,
                spec: spec(self.tool, self.def, *action, &self.visible, self.loose),
                action: *action,
            })
            .collect()
    }

    fn env(&self) -> Env<'_> {
        Env {
            value: &self.value,
            message: &self.message,
            names: &self.names,
        }
    }

    async fn call(&self, action: Action, args: Value) -> Result<Value, String> {
        if let Scope::Empty(column) = &self.scope {
            return Err(format!(
                "this table cannot be reached in this run: the value its rows are limited by ({column}) is empty"
            ));
        }
        let args = match args {
            Value::Record(r) => r,
            _ => Arc::new(Record::new()),
        };
        if !action.writes() {
            let data = self.current().await?;
            return self.read(action, &args, &data);
        }
        let planned: Plan<'_> = Box::new(move |data: &TableData| self.plan(action, &args, data));
        match (self.access, &self.stand_in) {
            (Access::Write(tables), None) => tables.change(&self.def.table, planned).await,
            _ => {
                let data = self.current().await?;
                let (changes, result) = planned(&data)?;
                check_changes(&data, &changes)?;
                Ok(not_written(result))
            }
        }
    }

    /// The table as it is now: a test run's stand-in, when it has one.
    async fn current(&self) -> Result<Arc<TableData>, String> {
        match (&self.stand_in, self.access) {
            (Some(made), _) => Ok(Arc::clone(made)),
            (None, Access::Read(t) | Access::Write(t)) => t.read(&self.def.table).await,
            (None, Access::None) => Err("this run reaches no data tables".to_owned()),
        }
    }

    fn read(&self, action: Action, args: &Record, data: &TableData) -> Result<Value, String> {
        let wanted = self.conditions(args.get("where"), data)?;
        let mut found = self.reached(data, &wanted)?;
        let mut out = Record::new();
        if action == Action::Count {
            out.insert("count".to_owned(), number(found.len()));
            return Ok(Value::record(out));
        }
        let descending = matches!(args.get("descending"), Some(Value::Bool(true)));
        let sort = match args.get("sort") {
            None | Some(Value::Null) => Vec::new(),
            Some(v) => {
                let column = crate::template::as_text(v);
                self.sees(&column).map_err(|e| format!("sort: {e}"))?;
                vec![(column, descending)]
            }
        };
        sort_rows(&mut found, &sort, data)?;
        let limit = whole(args.get("limit"))
            .unwrap_or(self.def.max_rows)
            .clamp(1, self.def.max_rows);
        let offset = whole(args.get("offset")).unwrap_or(0);
        let more = found.len() > offset.saturating_add(limit);
        let rows = found
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(_, shown)| self.seen(&shown))
            .collect();
        out.insert("rows".to_owned(), Value::list(rows));
        out.insert("more".to_owned(), Value::Bool(more));
        Ok(Value::record(out))
    }

    /// A write's changes and what the model is told of it, from the table as it is.
    fn plan(&self, action: Action, args: &Record, data: &TableData) -> Result<(Changes, Value), String> {
        let now = now_ms();
        let mut changes = Changes {
            next_id: data.next_id.max(1),
            ..Changes::default()
        };
        let scope = self.ready(data)?;
        let env = self.env();
        let inside = |row: &Row| self.inside(&scope, &row.shown(&data.columns), &env);
        let mut out = Record::new();
        match action {
            Action::Insert => {
                let row = Row {
                    id: changes.next_id,
                    values: Arc::new(self.row(args.get("row"), data)?),
                    created: now,
                    updated: now,
                };
                if !inside(&row)? {
                    return Err(OUTSIDE.to_owned());
                }
                changes.next_id += 1;
                changes.put.push(row);
            }
            Action::Update => {
                let set = self.given(args.get("set"), "set", data)?;
                if set.is_empty() {
                    return Err("set: at least one column, with its new value".to_owned());
                }
                for (row, _) in self.meant(args, data, "change")? {
                    let mut values = row.values.as_ref().clone();
                    values.extend(set.iter().map(|(k, v)| (k.clone(), v.clone())));
                    let changed = Row {
                        values: Arc::new(values),
                        updated: now,
                        ..row.clone()
                    };
                    if !inside(&changed)? {
                        return Err(OUTSIDE.to_owned());
                    }
                    changes.put.push(changed);
                }
            }
            Action::Upsert => {
                let values = self.row(args.get("row"), data)?;
                if let Some(missing) = self
                    .def
                    .key
                    .iter()
                    .find(|k| values.get(*k).is_none_or(Value::is_null))
                {
                    return Err(format!("row: the key column {missing} needs a value"));
                }
                // The row is looked for among the rows the tool reaches: one outside the scope is never changed.
                let same: Vec<&Row> = self
                    .reached(data, &[])?
                    .into_iter()
                    .map(|(row, _)| row)
                    .filter(|row| {
                        self.def.key.iter().all(|k| {
                            super::equal(
                                row.values.get(k).unwrap_or(&Value::Null),
                                values.get(k).unwrap_or(&Value::Null),
                            )
                        })
                    })
                    .collect();
                self.within(same.len(), "change")?;
                for row in &same {
                    let mut merged = row.values.as_ref().clone();
                    merged.extend(values.iter().map(|(k, v)| (k.clone(), v.clone())));
                    let changed = Row {
                        values: Arc::new(merged),
                        updated: now,
                        ..(*row).clone()
                    };
                    if !inside(&changed)? {
                        return Err(OUTSIDE.to_owned());
                    }
                    changes.put.push(changed);
                }
                if same.is_empty() {
                    let row = Row {
                        id: changes.next_id,
                        values: Arc::new(values),
                        created: now,
                        updated: now,
                    };
                    if !inside(&row)? {
                        return Err(OUTSIDE.to_owned());
                    }
                    changes.next_id += 1;
                    changes.put.push(row);
                }
                out.insert("inserted".to_owned(), number(usize::from(same.is_empty())));
                out.insert("updated".to_owned(), number(same.len()));
            }
            Action::Delete => {
                let gone = self.meant(args, data, "delete")?;
                changes.delete = gone.iter().map(|(row, _)| row.id).collect();
                out.insert("count".to_owned(), number(gone.len()));
                let rows = gone.iter().map(|(_, shown)| self.seen(shown)).collect();
                out.insert("rows".to_owned(), Value::list(rows));
                return Ok((changes, Value::record(out)));
            }
            Action::Get | Action::Count => {}
        }
        let rows = changes
            .put
            .iter()
            .map(|row| self.seen(&row.shown(&data.columns)))
            .collect();
        let mut result = Record::new();
        result.insert("count".to_owned(), number(changes.put.len()));
        result.extend(out);
        result.insert("rows".to_owned(), Value::list(rows));
        Ok((changes, Value::record(result)))
    }

    /// The rows an update or a delete means: inside the scope, every condition holding - at least one condition, and
    /// at most the tool's most rows.
    fn meant<'d>(
        &self,
        args: &Record,
        data: &'d TableData,
        what: &str,
    ) -> Result<Vec<(&'d Row, Value)>, String> {
        let wanted = self.conditions(args.get("where"), data)?;
        if wanted.is_empty() {
            return Err(format!("where: at least one condition - which rows to {what}"));
        }
        let rows = self.reached(data, &wanted)?;
        self.within(rows.len(), what)?;
        Ok(rows)
    }

    fn within(&self, rows: usize, what: &str) -> Result<(), String> {
        let most = self.def.max_rows;
        if rows > most {
            return Err(format!(
                "the conditions meet {rows} rows, and a call may {what} at most {most}: narrow them - nothing was \
                 written"
            ));
        }
        Ok(())
    }

    /// The rows inside the scope that every one of `wanted` holds for, each beside its shown form, in id order.
    fn reached<'d>(&self, data: &'d TableData, wanted: &[Ready]) -> Result<Vec<(&'d Row, Value)>, String> {
        let scope = self.ready(data)?;
        let env = self.env();
        let mut out = Vec::new();
        for row in data.rows.values() {
            let shown = row.shown(&data.columns);
            if self.inside(&scope, &shown, &env)?
                && wanted
                    .iter()
                    .all(|(column, op, _, value)| compare(*op, &cell(&shown, column), value))
            {
                out.push((row, shown));
            }
        }
        Ok(out)
    }

    /// The scope for the table as it is: each comparison's value read as its column's type.
    fn ready(&self, data: &TableData) -> Result<Bounds<'_>, String> {
        Ok(match &self.scope {
            Scope::All => Bounds::All,
            Scope::Empty(_) => Bounds::Nothing,
            Scope::Formula(condition) => Bounds::Formula(condition),
            Scope::Tests { any, tests } => Bounds::Tests {
                any: *any,
                tests: tests
                    .iter()
                    .map(|(column, op, value)| {
                        let kind = data.readable(column).map_err(|e| format!("where: {e}"))?;
                        let value = if matches!(op, Op::Empty | Op::NotEmpty) {
                            Value::Null
                        } else {
                            typed(kind, *op, value).map_err(|e| format!("where {column}: {e}"))?
                        };
                        Ok((column.clone(), *op, kind, value))
                    })
                    .collect::<Result<_, String>>()?,
            },
        })
    }

    fn inside(&self, scope: &Bounds<'_>, shown: &Value, env: &Env<'_>) -> Result<bool, String> {
        Ok(match scope {
            Bounds::All => true,
            Bounds::Nothing => false,
            Bounds::Formula(condition) => holds(condition, env, shown)?,
            Bounds::Tests { any, tests } => {
                let mut results = tests
                    .iter()
                    .map(|(column, op, _, value)| compare(*op, &cell(shown, column), value));
                if *any {
                    results.any(|r| r)
                } else {
                    results.all(|r| r)
                }
            }
        })
    }

    /// The model's conditions: each on a column it sees, its value read as that column's type - a value as it is,
    /// never a formula.
    fn conditions(&self, given: Option<&Value>, data: &TableData) -> Result<Vec<Ready>, String> {
        let items = match given {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::List(items)) => items,
            Some(_) => return Err("where: a list of conditions, each {column, op, value}".to_owned()),
        };
        if items.len() > MAX_CONDITIONS {
            return Err(format!("where: at most {MAX_CONDITIONS} conditions"));
        }
        items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let at = format!("where[{i}]");
                let Value::Record(c) = item else {
                    return Err(format!("{at}: {{column, op, value}}"));
                };
                let column = c.get("column").map(crate::template::as_text).unwrap_or_default();
                self.sees(&column).map_err(|e| format!("{at}.column: {e}"))?;
                let said = c.get("op").map(crate::template::as_text).unwrap_or_default();
                let op = Op::parse(&said).ok_or_else(|| {
                    format!(
                        "{at}.op: =, !=, <, <=, >, >=, contains, starts_with, ends_with, empty or not_empty, not \
                         {said:?}"
                    )
                })?;
                let kind = data.readable(&column).map_err(|e| format!("{at}: {e}"))?;
                let value = match (op, c.get("value")) {
                    (Op::Empty | Op::NotEmpty, _) => Value::Null,
                    (_, None) => return Err(format!("{at}.value: what the column is compared with")),
                    (_, Some(given)) => typed(kind, op, given).map_err(|e| format!("{at}: {column}: {e}"))?,
                };
                Ok((column, op, kind, value))
            })
            .collect()
    }

    /// A row the model gives, for an insert or an upsert: its values, with those the scope says a row inside it has.
    fn row(&self, given: Option<&Value>, data: &TableData) -> Result<Record, String> {
        let mut values = self.given(given, "row", data)?;
        if let Scope::Tests { any: false, tests } = &self.scope {
            for (column, op, value) in tests {
                if *op == Op::Equal && !values.contains_key(column) {
                    let kind = data.column(column)?;
                    let value = coerce(kind, value).map_err(|e| format!("where {column}: {e}"))?;
                    values.insert(column.clone(), value);
                }
            }
        }
        Ok(values)
    }

    /// The values the model gives by column: each a column it may write, of that column's type.
    fn given(&self, given: Option<&Value>, at: &str, data: &TableData) -> Result<Record, String> {
        let Some(Value::Record(fields)) = given else {
            return Err(format!("{at}: the values by column, as {{\"status\": \"paid\"}}"));
        };
        if let Some(other) = fields.keys().find(|name| !self.writes(name)) {
            let writable: Vec<&str> = self
                .visible
                .iter()
                .map(|(n, _)| n.as_str())
                .filter(|n| !SYSTEM_COLUMNS.contains(n))
                .collect();
            return Err(format!(
                "{at}: {other} is not a column this tool may write (it writes: {})",
                if writable.is_empty() {
                    "none".to_owned()
                } else {
                    writable.join(", ")
                }
            ));
        }
        row_values(data, fields).map_err(|e| format!("{at}: {e}"))
    }

    /// Whether the model may name `column` in a condition or a sort.
    fn sees(&self, column: &str) -> Result<(), String> {
        if self.visible.iter().any(|(n, _)| n == column) || (self.loose && !column.is_empty()) {
            return Ok(());
        }
        let seen: Vec<&str> = self.visible.iter().map(|(n, _)| n.as_str()).collect();
        Err(format!(
            "{column:?} is not a column this tool reads (it reads: {})",
            seen.join(", ")
        ))
    }

    fn writes(&self, column: &str) -> bool {
        !SYSTEM_COLUMNS.contains(&column) && (self.loose || self.visible.iter().any(|(n, _)| n == column))
    }

    /// A row as the model is given it: the columns it sees, and no other.
    fn seen(&self, shown: &Value) -> Value {
        if self.loose {
            return shown.clone();
        }
        Value::record(
            self.visible
                .iter()
                .map(|(name, _)| (name.clone(), cell(shown, name)))
                .collect(),
        )
    }
}

/// One action of a table tool, as the agent's turns call it.
pub(in crate::run) struct TableActionTool<'t, 'r> {
    table: &'t OpenTable<'r>,
    spec: ToolSpec,
    action: Action,
}

impl Tool for TableActionTool<'_, '_> {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call<'b>(&'b self, args: Value) -> Pending<'b> {
        Box::pin(self.table.call(self.action, args))
    }

    fn kind(&self) -> &str {
        "table"
    }

    fn place(&self) -> String {
        format!("the table {}", self.table.def.table)
    }
}

/// A scope worked out with the run's values (`env`, the model's names left out).
fn scope(filter: &Filter, env: &Env<'_>) -> Result<Scope, String> {
    Ok(match filter {
        Filter::All => Scope::All,
        Filter::Expression(condition) => Scope::Formula(condition.clone()),
        Filter::Tests { any, tests } => {
            let mut out = Vec::with_capacity(tests.len());
            for t in tests {
                let value = match &t.value {
                    None => Value::Null,
                    Some(template) => template
                        .value(env)
                        .map_err(|e| format!("where {}: {e}", t.column))?,
                };
                // A comparison with nothing would reach rows the workflow never meant: none is reached.
                if !matches!(t.op, Op::Empty | Op::NotEmpty) && empty(&value) {
                    return Ok(Scope::Empty(t.column.clone()));
                }
                out.push((t.column.clone(), t.op, value));
            }
            Scope::Tests {
                any: *any,
                tests: out,
            }
        }
    })
}

/// A test run's stand-in for a table not made yet: empty, with the columns the tool names - any column taken.
fn stand_in(def: &TableToolDef) -> TableData {
    let mut columns: Vec<Column> = Vec::new();
    let named = def.columns.iter().flatten().map(String::as_str);
    for name in named
        .chain(def.scoped())
        .chain(def.key.iter().map(String::as_str))
    {
        if !SYSTEM_COLUMNS.contains(&name) && !columns.iter().any(|c| c.name == name) {
            columns.push(Column {
                name: name.to_owned(),
                kind: ColumnType::Json,
            });
        }
    }
    TableData {
        name: def.table.clone(),
        columns,
        next_id: 1,
        stand_in: true,
        ..TableData::default()
    }
}

fn cell(shown: &Value, column: &str) -> Value {
    match shown {
        Value::Record(r) => r.get(column).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// A whole number the model gave, if it is one.
fn whole(v: Option<&Value>) -> Option<usize> {
    match v {
        Some(Value::Number(n)) if n.fract().is_zero() => n.to_usize(),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::keep_values::{KeepValues, on_this_thread};

    fn opened(effects: &dyn Effects, def: &TableToolDef, value: &Value) -> Result<Vec<ToolSpec>, String> {
        let tool = ToolSpec {
            name: "orders".to_owned(),
            description: "The orders.".to_owned(),
            parameters: serde_json::json!({}),
        };
        let env = Env::of(value);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let open = OpenTable::open(effects, &tool, def, &env).await?;
                Ok(open.tools().iter().map(|t| t.spec().clone()).collect())
            })
    }

    fn orders() -> TableToolDef {
        TableToolDef {
            table: "orders".to_owned(),
            actions: vec![Action::Get, Action::Insert],
            scope: Filter::All,
            columns: Some(vec!["order_no".to_owned()]),
            max_rows: 10,
            key: Vec::new(),
        }
    }

    #[test]
    fn an_installation_that_keeps_nothing_reaches_no_table_and_one_that_keeps_values_does() {
        let test = crate::run::DryRun::default();
        on_this_thread(KeepValues::None);
        let refused = opened(&test, &orders(), &Value::Null).unwrap_err();
        assert!(
            refused.contains("a data table needs Keep run data and tables"),
            "{refused}"
        );
        on_this_thread(KeepValues::All);
        let specs = opened(&test, &orders(), &Value::Null).unwrap();
        let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["orders_get", "orders_insert"]);
    }

    #[test]
    fn a_whole_number_is_one_without_a_fraction() {
        let n = |j: serde_json::Value| whole(Some(&Value::from_json(&j)));
        assert_eq!(n(serde_json::json!(3)), Some(3));
        assert_eq!(n(serde_json::json!(2.5)), None);
        assert_eq!(n(serde_json::json!(-1)), None);
        assert_eq!(n(serde_json::json!("4")), None);
    }
}
