# Data tables

A workspace's **Tables** page holds its data tables: rows its workflows read and write, kept between runs.

Tables, and a workflow's state, need an installation that keeps run data and tables: one that keeps nothing refuses a
workflow that uses them, saying it "needs Keep run data and tables" ([Keep nothing](keep-nothing.md)).

- **A table** has a name and typed columns: **text**, **number**, **boolean** (true or false), **datetime** (ISO 8601;
  a date alone is midnight UTC) and **JSON** (any value). Every row also has an **id** (given in the order rows are
  added, never twice), **created_at** and **updated_at**. Make one empty, or from a CSV file: its header names the
  columns, and each column's type is read from what it holds. Columns can be added, renamed, given another type (each
  value is read again as it; refused, saying which row, when one cannot be) and removed, with their values.
- **Its rows** show a page at a time, sorted by any column and filtered by a formula (`{{ row.score > 10 }}`). Click a
  cell to change it; add and delete rows; import CSV into the table and export it as CSV (a cell a spreadsheet would
  run as a formula is written with a `'` before it, and read back without it).

**The Data table step** (`table`) does one thing to one table:

```yaml
- name: known
  table: { name: leads, action: get, where: { email: '{{ value.email }}' }, limit: 1 }
- name: keep
  table: { name: leads, action: upsert, key: email, row: { email: '{{ value.email }}', score: '{{ value.score }}' } }
- name: warm
  table: { name: leads, action: update, where: "{{ row.score > 50 }}", set: { hot: true, score: '{{ row.score + 10 }}' } }
- name: quiet
  table: { name: leads, action: delete, match: any, where: [{ column: email, op: empty }, { column: score, op: "<", value: "1" }] }
```

| Action | Takes | Gives |
|---|---|---|
| `get` | `where`, `match`, `sort` (a column or a list; `-score` for highest first), `limit` (100 unless it says, at most 10,000), `offset` | the rows: each its `id`, its columns, `created_at`, `updated_at` |
| `count` | `where`, `match` | `{count}` |
| `insert` | `row` (its values by column), or `rows` (a formula giving a list of records, as `'{{ steps.orders.rows }}'`) | `{count, rows}` |
| `update` | `where` (needed), `set` (values by column, where `row` is the row as it is) | `{count, rows}` |
| `upsert` | `key` (a column, or a list), `row` | `{count, inserted, updated, rows}`: the rows whose key columns hold the row's values are set to it; when none does, it is added |
| `delete` | `where` (needed) | `{count, rows}`, as they were |

`where` is a formula over `row` (`{{ And(row.score > 50, row.owner = value.owner) }}`), columns that must hold values
(`{status: new}`), or comparisons (`[{column, op, value}]`: `=`, `!=`, `<`, `<=`, `>`, `>=`, `contains`, `starts_with`
and `ends_with` - those three whatever the letters' case - `empty` and `not_empty`; `match: any` for any one of them).
A value is text or a formula, read as its column's type. To change or delete every row, write `where: "{{ true }}"`.

**What a workflow keeps between runs** - a cursor, a counter, the last id seen - is its **state**, a record of names
and values of its own:

- The **Keep between runs** step (`state`) reads it (`state: {}` for all of it, `{get: last_id}`, `{get: [a, b]}`),
  sets values (`{set: {runs: "{{ If(IsBlank(state.runs), 1, state.runs + 1) }}"}}`, where `state` is what it keeps now; a
  value set to null is forgotten), forgets some (`{delete: [a]}`) or all (`{clear: true}`).
- A JavaScript or Python step with `state: true` (*Give it the workflow's state*) is given it as `state`, and what it
  leaves there is kept: `state.seen = (state.seen || 0) + 1`. The script never reaches where it is kept: the state goes
  in with what the script is given, and comes back with its answer.
- The Tables page shows each workflow's state, and clears it.

**Two runs at once.** A change is worked out from the rows as they are while the table's **turn** is held - one
writer at a time per table, on every node of a cluster - so two runs adding one to the same row count two, and two
runs upserting the same key make one row. The values a script changed in its state are kept unless another run changed
one of the same values while the script ran (a change to another value is kept beside the script's); if one did, the
script (which only computes) runs again on the new state, up to ten times, and the step fails after that, saying so.
Reads take no turn: they see every change written before them.

**Trying.** Test and Preview read the tables and work a write out, and show it (`"test": "not written"`); nothing is
written. A script's state that would have been kept is shown in the step's logs. `openduct workflow test` has no
tables: each reads as empty, any column taken.

**Limits.** 100 tables a workspace, 50 columns a table, 50,000 rows a table, 64 KiB a row, 50 MiB for a workspace's
tables in all; 1,000 values and 256 KiB for a workflow's state; a step changes at most 10,000 rows; a CSV of up to 1 MiB
is imported at a time. A change waits at most 20 seconds for its table's turn, and one whose work takes longer than 7
seconds is given up, writing nothing.

**Where they are kept.** In the broker, in a compacted topic of the studio's own (`__openduct.model.tables`), as the
studio keeps everything: no database to run. Every node of a cluster reads it, and holds every workspace's tables in
memory. A node that stops while holding a table's turn holds it at most 10 seconds; the nodes' clocks should agree to
within a second (NTP).
