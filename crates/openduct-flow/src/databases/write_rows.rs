// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A list of records written to a table in one step: added, or - by a key - added or updated.
//!
//! ```yaml
//! - name: keep
//!   postgres:
//!     credential: warehouse
//!     transaction: true
//!     write_rows:
//!       table: ads_daily
//!       rows: '{{ steps.pull.items }}'
//!       key: [account_id, day]
//!       add: { run_id: '{{ run.id }}' }
//! ```
//!
//! The step writes the SQL itself, in each database's own way, so the workflow carries no SQL for it. The names
//! (table, columns) are checked against a strict pattern and quoted; every value goes as a parameter, as in any
//! other SQL step. The rows are cut into statements by `batch` and by how many parameters the database takes in
//! one statement.

use std::collections::HashSet;

use openduct_connect::sql::{Limits, Mode, Param, Statement};
use openduct_expr::{Compiled, Env, Value};
use serde_json::{Map, Value as Json, json};

use super::{DatabaseRequest, Db, MAX_PARAM_BYTES, MOST_ROWS, Query, param_of};
use crate::run::Effects;

/// The most rows one step writes, and the most columns of one.
const MAX_ROWS: usize = 50_000;
const MAX_COLUMNS: usize = 200;
/// The rows of one statement: by default, and at most (SQL Server takes 1,000 rows in one `VALUES`).
const BATCH: usize = 500;
const MOST_BATCH: usize = 1_000;
const SETTINGS: &[&str] = &["table", "rows", "key", "columns", "add", "on_conflict", "batch"];

/// What happens to a row whose key the table already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    /// Its other columns are set to the new values, when any differs.
    Update,
    /// The table's row is kept as it is.
    Keep,
    /// The database refuses it, as it does any second row with a unique value.
    Fail,
}

/// The `write_rows` of a database step.
#[derive(Debug, Clone)]
pub struct WriteRows {
    /// The table, as the parts of its name: `[schema, table]`.
    pub table: Vec<String>,
    pub rows: Compiled,
    pub key: Vec<String>,
    /// The columns written; without them, the names of the first row.
    pub columns: Option<Vec<String>>,
    /// Columns given the same value on every row.
    pub add: Vec<(String, Compiled)>,
    pub on_conflict: Conflict,
    pub batch: usize,
}

/// Whether `name` may be a table's or a column's: letters, digits and `_`, not starting with a digit, at most 63.
/// Anything else is refused rather than quoted, so no name can end its own quotes.
pub(crate) fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 63
}

const NAME: &str = "letters, digits and _, not starting with a digit";

fn names(v: Option<&Json>, at: &str) -> Result<Option<Vec<String>>, String> {
    let list = match v {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::String(one)) => vec![one.clone()],
        Some(Json::Array(items)) => items
            .iter()
            .map(|i| i.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("{at}: a list of column names"))?,
        Some(_) => return Err(format!("{at}: a list of column names")),
    };
    if list.len() > MAX_COLUMNS {
        return Err(format!("{at}: at most {MAX_COLUMNS}"));
    }
    let mut seen = HashSet::new();
    for name in &list {
        if !is_name(name) {
            return Err(format!("{at}: {name:?} is not a column's name ({NAME})"));
        }
        if !seen.insert(name.as_str()) {
            return Err(format!("{at}: {name} is there twice"));
        }
    }
    Ok(Some(list))
}

/// Reads a step's `write_rows`.
pub(crate) fn parse(
    body: &Json,
    at: &str,
    expression: &dyn Fn(&Json, &str) -> Result<Compiled, String>,
) -> Result<WriteRows, String> {
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: table, rows and, to update rows already there, key"))?;
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of write_rows ({})",
            SETTINGS.join(", ")
        ));
    }
    let table: Vec<String> = s
        .get("table")
        .and_then(Json::as_str)
        .map(|t| t.trim().split('.').map(str::to_owned).collect())
        .unwrap_or_default();
    if table.is_empty() || table.len() > 3 || !table.iter().all(|p| is_name(p)) {
        return Err(format!(
            "{at}.table: the table's name, as orders or sales.orders ({NAME})"
        ));
    }
    let rows = expression(
        s.get("rows")
            .ok_or_else(|| format!("{at}.rows: a formula for the list of records to write"))?,
        &format!("{at}.rows"),
    )?;
    let key = names(s.get("key"), &format!("{at}.key"))?.unwrap_or_default();
    let columns = names(s.get("columns"), &format!("{at}.columns"))?;
    if columns.as_ref().is_some_and(Vec::is_empty) {
        return Err(format!(
            "{at}.columns: the columns to write, or leave it out for the first row's"
        ));
    }
    let mut add = Vec::new();
    match s.get("add") {
        None | Some(Json::Null) => {}
        Some(Json::Object(by_name)) => {
            for (name, v) in by_name {
                if !is_name(name) {
                    return Err(format!("{at}.add: {name:?} is not a column's name ({NAME})"));
                }
                add.push((name.clone(), expression(v, &format!("{at}.add.{name}"))?));
            }
        }
        Some(_) => return Err(format!("{at}.add: a formula for each column added to every row")),
    }
    let on_conflict = match s.get("on_conflict").and_then(Json::as_str) {
        None if s.get("on_conflict").is_none_or(Json::is_null) => {
            if key.is_empty() {
                Conflict::Fail
            } else {
                Conflict::Update
            }
        }
        Some("update") => Conflict::Update,
        Some("keep") => Conflict::Keep,
        Some("fail") => Conflict::Fail,
        _ => return Err(format!("{at}.on_conflict: update, keep or fail")),
    };
    if key.is_empty() && on_conflict != Conflict::Fail {
        return Err(format!(
            "{at}.key: the columns that say a row is already there (the table needs a unique index on them)"
        ));
    }
    let batch = match s.get("batch") {
        None | Some(Json::Null) => BATCH,
        Some(n) => n
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (1..=MOST_BATCH).contains(n))
            .ok_or_else(|| format!("{at}.batch: how many rows a statement writes, 1 to {MOST_BATCH}"))?,
    };
    Ok(WriteRows {
        table,
        rows,
        key,
        columns,
        add,
        on_conflict,
        batch,
    })
}

/// A name as its database quotes names. Only names [`is_name`] passed reach here.
fn quoted(db: Db, name: &str) -> String {
    match db {
        Db::Postgres => format!("\"{name}\""),
        Db::Mysql => format!("`{name}`"),
        Db::SqlServer => format!("[{name}]"),
    }
}

/// The most parameters one statement is given: PostgreSQL's count is sent as 16 signed bits here, MySQL takes
/// 65,535, SQL Server 2,100 (some of them the procedure's own).
fn most_params(db: Db) -> usize {
    match db {
        Db::Postgres => 32_767,
        Db::Mysql => 65_535,
        Db::SqlServer => 2_000,
    }
}

/// How many rows of `columns` columns one statement takes.
pub(crate) fn rows_per_statement(db: Db, columns: usize, batch: usize) -> usize {
    batch.min(most_params(db) / columns.max(1)).max(1)
}

/// `(v, v), (v, v)`: a place for every value of `rows` rows of `columns` columns.
fn places(db: Db, columns: usize, rows: usize) -> String {
    let mut out = String::new();
    let mut n = 0usize;
    for r in 0..rows {
        out.push_str(if r == 0 { "(" } else { ", (" });
        for c in 0..columns {
            n += 1;
            if c > 0 {
                out.push_str(", ");
            }
            match db {
                Db::Postgres => out.push_str(&format!("${n}")),
                Db::Mysql => out.push('?'),
                Db::SqlServer => out.push_str(&format!("@p{n}")),
            }
        }
        out.push(')');
    }
    out
}

/// The statement that writes `rows` rows of `columns` to `table`.
pub(crate) fn statement(
    db: Db,
    table: &[String],
    columns: &[String],
    key: &[String],
    on_conflict: Conflict,
    rows: usize,
) -> String {
    let q = |n: &String| quoted(db, n);
    let list = |names: &[String]| names.iter().map(q).collect::<Vec<_>>().join(", ");
    let table = table.iter().map(q).collect::<Vec<_>>().join(".");
    let values = places(db, columns.len(), rows);
    let rest: Vec<&String> = columns.iter().filter(|c| !key.contains(c)).collect();
    // With nothing but the key to write, a row already there has nothing to update.
    let on_conflict = if on_conflict == Conflict::Update && rest.is_empty() {
        Conflict::Keep
    } else {
        on_conflict
    };
    let insert = format!("INSERT INTO {table} ({}) VALUES {values}", list(columns));
    match (db, on_conflict) {
        (_, Conflict::Fail) => insert,
        (Db::Postgres, Conflict::Keep) => format!(
            "WITH written AS (INSERT INTO {table} ({}) VALUES {values} ON CONFLICT ({}) DO NOTHING RETURNING 1) \
             SELECT count(*) AS inserted, 0 AS updated FROM written",
            list(columns),
            list(key)
        ),
        (Db::Postgres, Conflict::Update) => {
            let set = rest
                .iter()
                .map(|c| format!("{0} = EXCLUDED.{0}", q(c)))
                .collect::<Vec<_>>()
                .join(", ");
            let side = |of: &str| {
                rest.iter()
                    .map(|c| format!("{of}.{}", q(c)))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            // A row whose values are all as they were is left alone, so it counts as unchanged; xmax is 0 only
            // on a row this statement added.
            format!(
                "WITH written AS (INSERT INTO {table} AS kept ({}) VALUES {values} ON CONFLICT ({}) DO UPDATE SET \
                 {set} WHERE ROW({}) IS DISTINCT FROM ROW({}) RETURNING (xmax = 0) AS added) SELECT count(*) FILTER \
                 (WHERE added) AS inserted, count(*) FILTER (WHERE NOT added) AS updated FROM written",
                list(columns),
                list(key),
                side("kept"),
                side("EXCLUDED")
            )
        }
        // MySQL has no list of key columns here: whichever unique key a row meets decides.
        (Db::Mysql, Conflict::Keep) => {
            let first = key.first().map(q).unwrap_or_default();
            format!("{insert} ON DUPLICATE KEY UPDATE {first} = {first}")
        }
        (Db::Mysql, Conflict::Update) => format!(
            "{insert} ON DUPLICATE KEY UPDATE {}",
            rest.iter()
                .map(|c| format!("{0} = VALUES({0})", q(c)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        (Db::SqlServer, _) => {
            let on = key
                .iter()
                .map(|c| format!("t.{0} = s.{0}", q(c)))
                .collect::<Vec<_>>()
                .join(" AND ");
            let side = |of: &str| {
                rest.iter()
                    .map(|c| format!("{of}.{}", q(c)))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let matched = if on_conflict == Conflict::Update {
                format!(
                    " WHEN MATCHED AND EXISTS (SELECT {} EXCEPT SELECT {}) THEN UPDATE SET {}",
                    side("s"),
                    side("t"),
                    rest.iter()
                        .map(|c| format!("t.{0} = s.{0}", q(c)))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            } else {
                String::new()
            };
            format!(
                "MERGE INTO {table} WITH (HOLDLOCK) AS t USING (VALUES {values}) AS s ({cols}) ON {on}{matched} WHEN \
                 NOT MATCHED THEN INSERT ({cols}) VALUES ({}) OUTPUT $action AS change;",
                side_all(columns, db),
                cols = list(columns),
            )
        }
    }
}

/// `s.[a], s.[b]`: the source's columns, for a MERGE's INSERT.
fn side_all(columns: &[String], db: Db) -> String {
    columns
        .iter()
        .map(|c| format!("s.{}", quoted(db, c)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The rows as the columns written and each row's values in their order: checked before anything is sent.
fn laid_out(
    w: &WriteRows,
    rows: &[Value],
    added: &[(String, Param)],
) -> Result<(Vec<String>, Vec<Vec<Param>>), String> {
    let record = |i: usize| match rows.get(i) {
        Some(Value::Record(r)) => Ok(r),
        Some(other) => Err(format!("rows[{i}]: a record, not {}", other.kind())),
        None => Err(format!("rows[{i}]: a record")),
    };
    let mut columns = match &w.columns {
        Some(given) => given.clone(),
        None => {
            let first: Vec<String> = record(0)?.keys().cloned().collect();
            if let Some(bad) = first.iter().find(|n| !is_name(n)) {
                return Err(format!(
                    "rows[0].{bad}: not a column's name ({NAME}): name the columns to write in columns"
                ));
            }
            first
        }
    };
    for (name, _) in added {
        if !columns.contains(name) {
            columns.push(name.clone());
        }
    }
    if columns.is_empty() || columns.len() > MAX_COLUMNS {
        return Err(format!("1 to {MAX_COLUMNS} columns, not {}", columns.len()));
    }
    if let Some(missing) = w.key.iter().find(|k| !columns.contains(k)) {
        return Err(format!(
            "key: {missing} is not one of the columns written ({})",
            columns.join(", ")
        ));
    }
    let key_at: Vec<usize> = w
        .key
        .iter()
        .filter_map(|k| columns.iter().position(|c| c == k))
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(rows.len());
    let mut bytes = 0usize;
    for i in 0..rows.len() {
        let r = record(i)?;
        // Named columns choose among a record's fields; without them every row has to have the first row's.
        if w.columns.is_none()
            && let Some(unknown) = r.keys().find(|k| !columns.contains(k))
        {
            return Err(format!(
                "rows[{i}].{unknown}: not one of the columns written ({}): name the columns in columns",
                columns.join(", ")
            ));
        }
        let values: Vec<Param> = columns
            .iter()
            .map(|c| {
                added
                    .iter()
                    .find(|(n, _)| n == c)
                    .map(|(_, p)| p.clone())
                    .or_else(|| r.get(c).map(param_of))
                    .unwrap_or(Param::Null)
            })
            .collect();
        bytes = bytes.saturating_add(values.iter().map(Param::size).sum::<usize>());
        if bytes > MAX_PARAM_BYTES {
            return Err(format!(
                "the values come to more than {} MiB",
                MAX_PARAM_BYTES / (1024 * 1024)
            ));
        }
        // Two rows of one key in a statement: PostgreSQL and SQL Server refuse it, MySQL keeps the last. Said
        // here, the same for all three.
        if w.on_conflict != Conflict::Fail {
            let key = key_at
                .iter()
                .map(|k| format!("{:?}", values.get(*k)))
                .collect::<Vec<_>>()
                .join("|");
            if !seen.insert(key) {
                return Err(format!(
                    "rows[{i}]: a second row with the same key ({}): keep one of them first",
                    w.key.join(", ")
                ));
            }
        }
        out.push(values);
    }
    Ok((columns, out))
}

/// The answers of the statements, from a step's result.
fn answers(result: &Json) -> Vec<&Json> {
    match result.get("results").and_then(Json::as_array) {
        Some(all) => all.iter().collect(),
        None => vec![result],
    }
}

/// What was written, from the statements' answers: how many rows were added, updated and left as they were, where
/// the database says.
fn counted(db: Db, on_conflict: Conflict, sent: usize, batches: usize, result: &Json) -> Json {
    let all = answers(result);
    let affected: u64 = all
        .iter()
        .filter_map(|a| a.get("affected").and_then(Json::as_u64))
        .sum();
    let first = |name: &str| -> u64 {
        all.iter()
            .filter_map(|a| a.pointer(&format!("/rows/0/{name}")).and_then(Json::as_u64))
            .sum()
    };
    let sent = sent as u64;
    let (inserted, updated) = match (db, on_conflict) {
        (_, Conflict::Fail) => (Some(affected), Some(0)),
        (Db::Postgres, _) => (Some(first("inserted")), Some(first("updated"))),
        (Db::Mysql, Conflict::Keep) => (Some(affected), Some(0)),
        // MySQL counts 1 for a row added and 2 for one updated: the two cannot be told apart from their sum.
        (Db::Mysql, Conflict::Update) => (None, None),
        (Db::SqlServer, _) => {
            let of = |what: &str| {
                all.iter()
                    .filter_map(|a| a.get("rows").and_then(Json::as_array))
                    .flatten()
                    .filter(|r| r.get("change").and_then(Json::as_str) == Some(what))
                    .count() as u64
            };
            (Some(of("INSERT")), Some(of("UPDATE")))
        }
    };
    let unchanged = match (inserted, updated) {
        (Some(i), Some(u)) => Json::from(sent.saturating_sub(i.saturating_add(u))),
        _ => Json::Null,
    };
    let mut out = Map::new();
    out.insert("rows".to_owned(), Json::from(sent));
    out.insert("inserted".to_owned(), inserted.map_or(Json::Null, Json::from));
    out.insert("updated".to_owned(), updated.map_or(Json::Null, Json::from));
    out.insert("unchanged".to_owned(), unchanged);
    if db == Db::Mysql {
        out.insert("affected".to_owned(), Json::from(affected));
    }
    out.insert("batches".to_owned(), Json::from(batches));
    Json::Object(out)
}

/// Runs a step's `write_rows`: the rows laid out and checked, cut into statements, sent through the run's effects.
/// The answer holds counts only, never the rows.
pub(crate) async fn run(
    effects: &dyn Effects,
    q: &Query,
    w: &WriteRows,
    credential: crate::apps::Credential,
    env: &Env<'_>,
) -> Result<Value, String> {
    let rows = w
        .rows
        .evaluate(env)
        .map_err(|e| format!("write_rows.rows: {e}"))?;
    let rows = match &rows {
        Value::List(rows) => rows,
        other => {
            return Err(format!(
                "write_rows.rows: a list of records, not {}",
                other.kind()
            ));
        }
    };
    if rows.len() > MAX_ROWS {
        return Err(format!(
            "write_rows.rows: {} rows: at most {MAX_ROWS} in one step",
            rows.len()
        ));
    }
    if rows.is_empty() {
        return Ok(Value::from_json(&counted(
            q.db,
            Conflict::Fail,
            0,
            0,
            &json!({ "affected": 0 }),
        )));
    }
    let mut added = Vec::with_capacity(w.add.len());
    for (name, formula) in &w.add {
        let value = formula
            .evaluate(env)
            .map_err(|e| format!("write_rows.add.{name}: {e}"))?;
        added.push((name.clone(), param_of(&value)));
    }
    let (columns, values) = laid_out(w, rows, &added).map_err(|e| format!("write_rows: {e}"))?;
    let per = rows_per_statement(q.db, columns.len(), w.batch);
    let statements: Vec<Statement> = values
        .chunks(per)
        .map(|chunk| Statement {
            sql: statement(q.db, &w.table, &columns, &w.key, w.on_conflict, chunk.len()),
            params: chunk.iter().flatten().cloned().collect(),
        })
        .collect();
    let batches = statements.len();
    let first_sql = statements.first().map(|s| s.sql.clone()).unwrap_or_default();
    let result = effects
        .database(DatabaseRequest {
            db: q.db,
            credential,
            statements,
            mode: Mode {
                transaction: q.transaction,
                read_only: false,
            },
            limits: Limits {
                // What comes back is a count, or (SQL Server) a word for each row of one statement.
                max_rows: MOST_ROWS,
                max_bytes: crate::run::MAX_RESULT,
                timeout: q.timeout,
            },
        })
        .await?;
    let result: Json = serde_json::from_str(&result.to_json()).map_err(|e| e.to_string())?;
    // A test run or a preview sent nothing: it shows where the rows would go and the first statement, not every
    // row's values.
    if let Some(test) = result.get("test") {
        return Ok(Value::from_json(&json!({
            "test": test,
            "database": result.get("database").cloned().unwrap_or(Json::Null),
            "table": w.table.join("."),
            "columns": columns,
            "rows": values.len(),
            "batches": batches,
            "sql": first_sql,
            "transaction": q.transaction,
        })));
    }
    Ok(Value::from_json(&counted(
        q.db,
        w.on_conflict,
        values.len(),
        batches,
        &result,
    )))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn read(body: Json) -> Result<WriteRows, String> {
        parse(&body, "steps[0].write_rows", &|v, at| {
            let source = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
            openduct_expr::compile("cel", &source).map_err(|e| format!("{at}: {e}"))
        })
    }

    fn s(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn each_database_gets_its_own_statement_with_names_quoted() {
        let (t, cols, key) = (
            s(&["sales", "ads"]),
            s(&["id", "day", "spend"]),
            s(&["id", "day"]),
        );
        assert_eq!(
            statement(Db::Postgres, &t, &cols, &[], Conflict::Fail, 2),
            r#"INSERT INTO "sales"."ads" ("id", "day", "spend") VALUES ($1, $2, $3), ($4, $5, $6)"#
        );
        assert_eq!(
            statement(Db::Postgres, &t, &cols, &key, Conflict::Update, 1),
            r#"WITH written AS (INSERT INTO "sales"."ads" AS kept ("id", "day", "spend") VALUES ($1, $2, $3) ON CONFLICT ("id", "day") DO UPDATE SET "spend" = EXCLUDED."spend" WHERE ROW(kept."spend") IS DISTINCT FROM ROW(EXCLUDED."spend") RETURNING (xmax = 0) AS added) SELECT count(*) FILTER (WHERE added) AS inserted, count(*) FILTER (WHERE NOT added) AS updated FROM written"#
        );
        assert_eq!(
            statement(Db::Postgres, &t, &cols, &key, Conflict::Keep, 1),
            r#"WITH written AS (INSERT INTO "sales"."ads" ("id", "day", "spend") VALUES ($1, $2, $3) ON CONFLICT ("id", "day") DO NOTHING RETURNING 1) SELECT count(*) AS inserted, 0 AS updated FROM written"#
        );
        assert_eq!(
            statement(Db::Mysql, &t, &cols, &key, Conflict::Update, 2),
            "INSERT INTO `sales`.`ads` (`id`, `day`, `spend`) VALUES (?, ?, ?), (?, ?, ?) ON DUPLICATE KEY UPDATE \
             `spend` = VALUES(`spend`)"
        );
        assert_eq!(
            statement(Db::Mysql, &t, &cols, &key, Conflict::Keep, 1),
            "INSERT INTO `sales`.`ads` (`id`, `day`, `spend`) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE `id` = `id`"
        );
        assert_eq!(
            statement(Db::SqlServer, &t, &cols, &key, Conflict::Update, 2),
            "MERGE INTO [sales].[ads] WITH (HOLDLOCK) AS t USING (VALUES (@p1, @p2, @p3), (@p4, @p5, @p6)) AS s \
             ([id], [day], [spend]) ON t.[id] = s.[id] AND t.[day] = s.[day] WHEN MATCHED AND EXISTS (SELECT \
             s.[spend] EXCEPT SELECT t.[spend]) THEN UPDATE SET t.[spend] = s.[spend] WHEN NOT MATCHED THEN INSERT \
             ([id], [day], [spend]) VALUES (s.[id], s.[day], s.[spend]) OUTPUT $action AS change;"
        );
        assert_eq!(
            statement(Db::SqlServer, &t, &cols, &key, Conflict::Keep, 1),
            "MERGE INTO [sales].[ads] WITH (HOLDLOCK) AS t USING (VALUES (@p1, @p2, @p3)) AS s ([id], [day], \
             [spend]) ON t.[id] = s.[id] AND t.[day] = s.[day] WHEN NOT MATCHED THEN INSERT ([id], [day], [spend]) \
             VALUES (s.[id], s.[day], s.[spend]) OUTPUT $action AS change;"
        );
        assert_eq!(
            statement(Db::SqlServer, &t, &cols, &[], Conflict::Fail, 1),
            "INSERT INTO [sales].[ads] ([id], [day], [spend]) VALUES (@p1, @p2, @p3)"
        );
        // Only the key to write: a row already there has nothing to update, so it is kept.
        assert_eq!(
            statement(Db::Mysql, &t, &key, &key, Conflict::Update, 1),
            statement(Db::Mysql, &t, &key, &key, Conflict::Keep, 1)
        );
    }

    #[test]
    fn statements_are_cut_by_rows_and_by_the_databases_parameters() {
        assert_eq!(rows_per_statement(Db::Postgres, 5, 500), 500);
        assert_eq!(rows_per_statement(Db::Postgres, 100, 1_000), 327);
        assert_eq!(rows_per_statement(Db::Mysql, 100, 1_000), 655);
        assert_eq!(rows_per_statement(Db::SqlServer, 5, 500), 400);
        assert_eq!(rows_per_statement(Db::SqlServer, 200, 500), 10);
        assert_eq!(rows_per_statement(Db::SqlServer, 3, 2), 2);
    }

    #[test]
    fn names_that_are_not_plain_are_refused_and_settings_checked() {
        let ok = read(
            json!({ "table": "sales.ads", "rows": "value.items", "key": ["id"], "add": { "run_id": "1" } }),
        )
        .unwrap();
        assert_eq!(ok.table, s(&["sales", "ads"]));
        assert_eq!(ok.on_conflict, Conflict::Update);
        assert_eq!(ok.batch, BATCH);
        let plain = read(json!({ "table": "ads", "rows": "value.items" })).unwrap();
        assert_eq!(plain.on_conflict, Conflict::Fail);
        for (body, says) in [
            (json!({ "table": "a;drop", "rows": "value" }), "the table's name"),
            (json!({ "table": "a\"b", "rows": "value" }), "the table's name"),
            (json!({ "table": "a.b.c.d", "rows": "value" }), "the table's name"),
            (json!({ "table": "1a", "rows": "value" }), "the table's name"),
            (json!({ "rows": "value" }), "the table's name"),
            (json!({ "table": "a" }), "rows"),
            (
                json!({ "table": "a", "rows": "value", "key": ["id`"] }),
                "not a column's name",
            ),
            (
                json!({ "table": "a", "rows": "value", "columns": ["a b"] }),
                "not a column's name",
            ),
            (
                json!({ "table": "a", "rows": "value", "columns": ["a", "a"] }),
                "twice",
            ),
            (
                json!({ "table": "a", "rows": "value", "add": { "x]": "1" } }),
                "not a column's name",
            ),
            (
                json!({ "table": "a", "rows": "value", "on_conflict": "keep" }),
                "key",
            ),
            (
                json!({ "table": "a", "rows": "value", "key": ["id"], "on_conflict": "replace" }),
                "update, keep or fail",
            ),
            (json!({ "table": "a", "rows": "value", "batch": 0 }), "batch"),
            (json!({ "table": "a", "rows": "value", "batch": 1_001 }), "batch"),
            (
                json!({ "table": "a", "rows": "value", "create": true }),
                "not a setting",
            ),
        ] {
            let e = read(body.clone()).unwrap_err();
            assert!(e.contains(says), "{body}: {e}");
        }
    }

    fn rows(j: Json) -> Vec<Value> {
        match Value::from_json(&j) {
            Value::List(l) => l.as_ref().clone(),
            _ => panic!(),
        }
    }

    #[test]
    fn rows_are_laid_out_by_column_and_checked_before_anything_is_sent() {
        let w = read(json!({ "table": "t", "rows": "value", "key": ["id"] })).unwrap();
        let added = vec![("run_id".to_owned(), Param::Text("r1".into()))];
        let (columns, values) =
            laid_out(&w, &rows(json!([{ "id": 1, "name": "a" }, { "id": 2 }])), &added).unwrap();
        assert_eq!(columns, s(&["id", "name", "run_id"]));
        // A row without a column gives a NULL; the added column is the same on every row.
        assert_eq!(
            values[1],
            vec![Param::Int(2), Param::Null, Param::Text("r1".into())]
        );
        for (given, says) in [
            (
                json!([{ "id": 1 }, { "id": 2, "colour": "red" }]),
                "rows[1].colour",
            ),
            (json!([{ "id": 1 }, 7]), "rows[1]: a record"),
            (
                json!([{ "id": 1 }, { "id": 1 }]),
                "a second row with the same key",
            ),
            (json!([{ "name": "x" }]), "key: id is not one of the columns"),
            (json!([{ "id": 1, "a b": 2 }]), "rows[0].a b"),
        ] {
            let e = laid_out(&w, &rows(given.clone()), &[]).unwrap_err();
            assert!(e.contains(says), "{given}: {e}");
        }
        // Named columns choose among a record's fields.
        let chosen = read(json!({ "table": "t", "rows": "value", "columns": ["id"] })).unwrap();
        let (columns, values) =
            laid_out(&chosen, &rows(json!([{ "id": 1, "other field": 2 }])), &[]).unwrap();
        assert_eq!(columns, s(&["id"]));
        assert_eq!(values, vec![vec![Param::Int(1)]]);
    }

    #[test]
    fn the_answer_is_counts_where_the_database_says() {
        let pg = json!({ "results": [
            { "rows": [{ "inserted": 3, "updated": 1 }], "affected": null },
            { "rows": [{ "inserted": 0, "updated": 2 }], "affected": null },
        ]});
        assert_eq!(
            counted(Db::Postgres, Conflict::Update, 10, 2, &pg),
            json!({ "rows": 10, "inserted": 3, "updated": 3, "unchanged": 4, "batches": 2 })
        );
        assert_eq!(
            counted(
                Db::Mysql,
                Conflict::Update,
                10,
                1,
                &json!({ "rows": [], "affected": 12 })
            ),
            json!({ "rows": 10, "inserted": null, "updated": null, "unchanged": null, "affected": 12, "batches": 1 })
        );
        assert_eq!(
            counted(
                Db::Mysql,
                Conflict::Keep,
                10,
                1,
                &json!({ "rows": [], "affected": 4 })
            ),
            json!({ "rows": 10, "inserted": 4, "updated": 0, "unchanged": 6, "affected": 4, "batches": 1 })
        );
        let merged = json!({ "rows": [{ "change": "INSERT" }, { "change": "UPDATE" }, { "change": "INSERT" }], "affected": 3 });
        assert_eq!(
            counted(Db::SqlServer, Conflict::Update, 5, 1, &merged),
            json!({ "rows": 5, "inserted": 2, "updated": 1, "unchanged": 2, "batches": 1 })
        );
        assert_eq!(
            counted(
                Db::SqlServer,
                Conflict::Fail,
                5,
                1,
                &json!({ "rows": [], "affected": 5 })
            ),
            json!({ "rows": 5, "inserted": 5, "updated": 0, "unchanged": 0, "batches": 1 })
        );
    }
}
