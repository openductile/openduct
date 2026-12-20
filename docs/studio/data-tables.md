# Data tables

A workspace's **Tables** page holds its data tables: rows its workflows read and write, kept between runs.

Tables, and a workflow's state, need an installation that keeps run data and tables: one that keeps nothing refuses a
workflow that uses them, saying it "needs Keep run data and tables" ([Keep nothing](keep-nothing.md)).

- **A table** has a name and typed columns: **text**, **number**, **boolean** (true or false), **datetime** (ISO 8601;
  a date alone is midnight UTC), **JSON** (any value) and **vector** (an embedding: a list of numbers, to
  [search by meaning](#search-by-meaning)). Every row also has an **id** (given in the order rows are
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
| `get` | `where`, `match`, `sort` (a column or a list; `-score` for highest first), `limit` (100 unless it says, at most 10,000), `offset`; `nearest` in place of the last three ([search by meaning](#search-by-meaning)); `vectors: true` | the rows: each its `id`, its columns (but its vectors, unless `vectors: true`), `created_at`, `updated_at` |
| `count` | `where`, `match` | `{count}` |
| `insert` | `row` (its values by column), or `rows` (a formula giving a list of records, as `'{{ steps.orders.rows }}'`) | `{count, rows}` |
| `update` | `where` (needed), `set` (values by column, where `row` is the row as it is) | `{count, rows}` |
| `upsert` | `key` (a column, or a list), `row` | `{count, inserted, updated, rows}`: the rows whose key columns hold the row's values are set to it; when none does, it is added |
| `delete` | `where` (needed) | `{count, rows}`, as they were |

`where` is a formula over `row` (`{{ And(row.score > 50, row.owner = value.owner) }}`), columns that must hold values
(`{status: new}`), or comparisons (`[{column, op, value}]`: `=`, `!=`, `<`, `<=`, `>`, `>=`, `contains`, `starts_with`
and `ends_with` - those three whatever the letters' case - `empty` and `not_empty`; `match: any` for any one of them).
A value is text or a formula, read as its column's type. To change or delete every row, write `where: "{{ true }}"`.

**An agent's tool.** An AI agent may use a table itself - `table: {name, actions}` among its tools - finding, counting,
adding and changing rows within the rows and columns the workflow says ([AI agents](ai-agents.md#a-data-table-as-a-tool)).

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

## Search by meaning

A **vector** column holds an embedding: the list of numbers a model makes of a text, so that texts that mean much
the same have vectors that point much the same way. Kept in a table, they let a step find the rows nearest a question
in meaning, not only those that share its words.

```yaml
- name: vector
  embed: { credential: model, input: '{{ value.question }}' }
- name: found
  table:
    name: notes
    action: get
    where: { source: telegram }
    nearest: { column: embedding, to: '{{ steps.vector.embedding }}', limit: 5, min_score: 0.3 }
```

- **The column.** Its length - how many numbers each vector holds, 1 to 4,096 - is set on the column (*Numbers in
  each vector*), or left empty: then the first vector written sets it, until the column holds none again. A vector of
  another length is refused when it is written, saying both lengths: vectors made by two models cannot be compared.
  So are a list that is empty or holds what is not a number, and a value that is not a list. A vector is written as
  the [embed step](../ai-steps.md#embed-text) gives it (`'{{ steps.vector.embedding }}'`), as a list in a formula, or
  as JSON text (`[0.12, -0.4, 0.9]`) - so a CSV file carries it, in and out. A number with more than nine significant
  digits is kept as the nearest 32-bit float, as short as it reads back the same; one with nine or fewer, as it is
  written.
- **`nearest`** gives the rows `where` keeps (all of them without one) whose vector in `column` is nearest `to`, the
  nearest first, at most `limit` (5 unless it says, at most 1,000), and only those whose score is at least `min_score`
  (from -1 to 1) when it says. Each row has its `score`: the cosine of the angle between its vector and `to`, to four
  places - 1 for the same direction, 0 for unrelated, -1 for opposite. Rows as near as each other keep the order they
  were added in. A row with no vector in the column, or one of zeros, is passed over; `to` of another length than the
  column's vectors, or of zeros, is refused. `sort`, `limit` and `offset` cannot be given beside it. A table with a
  column called `score` is refused a `nearest`: rename the column.
- **What a score means** depends on the model: each scores related texts in its own range. Try a few questions with
  **Preview**, and see their rows' scores, before setting `min_score`.
- **Rows leave their vectors out.** A table step's rows - a `get`'s, with `nearest` or without, and those a write
  gives back - come without their vector columns: each is hundreds of numbers, there to be searched rather than read,
  and a step that hands the rows on to a model would send them too. A `get` with `vectors: true` gives them.
- **How it searches**: every row `where` keeps is compared, in full - an exact search, with nothing left out and no
  index to build. Timed on an Apple M2 Pro, in an optimised build, the fastest of five searches each:

  | Rows | Numbers in each vector | As kept | The 5 nearest of all | Of half the rows (a `where`) |
  |---|---|---|---|---|
  | 1,000 | 1,536 | 19.0 MiB | 6.2 ms | 3.9 ms |
  | 2,600 | 1,536 | 49.4 MiB | 14.9 ms | 8.8 ms |
  | 1,300 | 3,072 | 49.2 MiB | 14.8 ms | 8.8 ms |
  | 50,000 | 64 | 44.9 MiB | 39.4 ms | 35.4 ms |

  A workspace's tables hold at most 50 MiB, and a table at most 50,000 rows, so these are about as large as a search
  gets; many short vectors take longer than fewer long ones of the same size. The test that times it is `how_long_the_nearest_rows_take_to_find` in `crates/openduct-flow/tests/meaning_search.rs`
  (`cargo test --release -p openduct-flow --test meaning_search -- --ignored --nocapture`).
- **How many fit.** A vector counts towards a row's 64 KiB and the workspace's 50 MiB as long as it is written: about
  20 KB for 1,536 numbers of nine significant digits (as the timed test writes them), so about 2,600 such rows fill a
  workspace; about 1,300 of 3,072 numbers, 5,200 of 768. The embed step's `dimensions` asks a model that can for shorter vectors. For more than that,
  keep the vectors in a vector database ([documents](documents.md)), which a workflow reaches the same way.
- **Making the table.** A workflow that writes an embed step's `embedding` to a column, or searches a column with
  `nearest`, has the studio offer to make the table with that column a vector - of the length `to` has, when its
  sample gives one.
- **Trying.** An embed step in a test run asks no model, so it gives no vector: a `nearest` given none finds no rows
  and says why in the step's record. **Preview** asks the model and searches the table for real.
