# SQL databases

A workflow reads and writes MySQL (and MariaDB), SQL Server (2012 and later, and Azure SQL) and PostgreSQL with a step
of each database's own - `mysql`, `sqlserver`, `postgres` - because the SQL is written for that database: its
placeholders, its quoting, its functions. In the builder they are *MySQL*, *SQL Server* and *Query a database*.

```yaml
steps:
  - name: order
    mysql:
      credential: shop-db
      sql: SELECT id, customer, total FROM orders WHERE id = :id AND status = :status
      params: { id: '{{ value.id }}', status: '{{ "paid" }}' }
  - name: pay
    sqlserver:
      credential: books
      transaction: true
      statements:
        - sql: UPDATE accounts SET balance = balance - :amount WHERE id = :account
          params: { amount: '{{ value.amount }}', account: '{{ value.from }}' }
        - sql: UPDATE accounts SET balance = balance + :amount WHERE id = :account
          params: { amount: '{{ value.amount }}', account: '{{ value.to }}' }
```

- **Values go beside the SQL, never into it.** Write `:name` where a value goes, and give each name its formula in
  `params`. A name may be used more than once. A value is sent as a parameter of its own type, so a value from a
  message cannot change what the SQL does. A `:name` inside a string, a quoted name or a comment is left alone, and
  so is PostgreSQL's `::type`: `:day::date` is the value `day`, as a date. A name without a value, a value whose
  name the SQL never uses, and SQL that is a formula, are refused when the workflow is read.
- **Or by place:** `params` as a list, one formula for each of the database's own places in order: MySQL's `?`,
  SQL Server's `@p1`, `@p2` ..., PostgreSQL's `$1`, `$2` .... A statement uses names or places, not both.
- **The answer:** `rows` (each a record of its columns), `count`, `columns`, and `affected` (the rows a statement
  changed; for several, all of them together); MySQL's `insert_id` when a row was given one. With more than one
  result, `results` holds each, and `rows` is the last that had columns.
- **Several statements** (`statements: [{sql, params}, ...]`, up to 20) run one after another on one connection;
  with `transaction: true` they are kept together or, one failing, none of them is (on SQL Server with XACT_ABORT
  on). A failure says which statement.
- **Only reads** (`read_only: true`), for an agent's tool or any step that must not change anything: the SQL is
  checked when the workflow is read - one statement, starting with `SELECT` or `WITH` (MySQL and PostgreSQL also
  `SHOW`, `EXPLAIN`, `VALUES`, `TABLE`; MySQL `DESCRIBE`), and none of the words that write or reach outside
  (`INSERT`, `UPDATE`, `DELETE`, `INTO`, `CALL`, `EXEC`, `SET`, `LOAD_FILE`, `OPENROWSET`, `pg_read_file` ...)
  anywhere outside strings and comments - and it runs in a read-only transaction the database keeps from writing,
  rolled back after (SQL Server has no read-only transaction: there it runs in one that is always rolled back). The
  check refuses some SQL that only reads (a column named like one of those words: quote it); it cannot know what a
  function of your own does. A database user that may only read is the sure way.
- **Limits:** `max_rows` (1,000 unless it says, at most 10,000: more is an error, so add a `LIMIT`, or `TOP` on SQL
  Server), `timeout` (30s unless it says, 1s to 5m, signing in included: MySQL is told to stop a SELECT then, SQL
  Server is told to stop what it is doing, PostgreSQL's `statement_timeout` is set), 4 MiB of rows (the step's
  result), 100 KiB of SQL and 100 values a statement, 16 MiB of values. A write whose returned rows pass `max_rows`
  is still done.
- **Test and Preview.** A test run sends nothing: it shows the database, the SQL and its values. A preview runs SQL
  that only reads (by the check above), to read only; SQL that writes - or that the database refuses to run in a
  read-only transaction - is shown, not sent.
- **This machine's own network:** a database whose name leads to the machine itself, its local network or a cloud's
  metadata address is refused unless OpenDuct is started with `--allow-private-network`. The address checked is the
  one connected to.
- **As an agent's tool:** any of these steps, with `params` from the model's arguments (`args.id`) and
  `read_only: true`.

The old `postgres` step (`credential`, `sql`, `params`) reads and runs as it always did: its values go as text, read
as the type their place calls for. With any of `statements`, `transaction`, `read_only`, `max_rows` or `timeout` it is
read as the others are, and its values keep their types.

## How values and rows are read

| A value | MySQL and MariaDB | SQL Server | PostgreSQL |
|---|---|---|---|
| A whole number | BIGINT | bigint | as text, in its place's type |
| A number with a fraction | DECIMAL, exact | decimal(38, its digits), exact (past 38 digits, as text) | as text |
| `true`, `false` | 1, 0 | bit | `true`, `false` |
| Text | VARCHAR (utf8mb4) | nvarchar(4000), or nvarchar(max) when longer | text |
| A time (`timestamp(...)`) | DATETIME, in UTC | datetime2(7), in UTC | timestamptz |
| A list or a record | its JSON, as text | its JSON, as text | its JSON |
| `null` | NULL | NULL | NULL |

| Columns | In a run |
|---|---|
| Integers (MySQL's signed and unsigned, YEAR; SQL Server's tinyint 0 to 255, smallint, int, bigint) | numbers, exact |
| DECIMAL, NUMERIC; SQL Server's money and smallmoney | numbers, exact (without trailing zeros) |
| FLOAT, DOUBLE, REAL | numbers |
| SQL Server's bit; PostgreSQL's boolean | `true`, `false`; MySQL's BOOL is TINYINT(1): 1 or 0 |
| MySQL's BIT | a number |
| Text: CHAR, VARCHAR, TEXT, ENUM, SET; nchar, nvarchar, ntext, xml | text. SQL Server's char, varchar and text are read in their collation's code page: Windows-1252 (the Latin collations) or UTF-8 (`_UTF8` collations); in another code page the characters past ASCII read as `�` - cast such a column to nvarchar |
| JSON (MySQL, PostgreSQL) | JSON |
| Binary: BINARY, VARBINARY, BLOB, GEOMETRY; binary, varbinary, image, and SQL Server's hierarchyid, geometry and geography | `\x` and hex |
| uniqueidentifier | `6F9619FF-8B86-D011-B42D-00C04FC964FF` |
| DATE | `2026-11-27` |
| MySQL's DATETIME and TIMESTAMP | `2026-11-27 09:30:05.123`, with the column's own fraction digits; TIMESTAMP in UTC |
| MySQL's TIME | `-26:03:04`: hours past 24 for a long one |
| SQL Server's datetime, smalldatetime, datetime2 | `2026-11-27T09:30:05.123` (datetime to the millisecond, as SQL Server rounds it; datetime2 with its own digits) |
| SQL Server's time, datetimeoffset | `09:30:05.1234567`; `2026-11-28T01:30:00+02:00`, in its own time |
| sql_variant | as the type it holds |
| MySQL 9's VECTOR; pgvector's vector | a list of numbers |
| PostgreSQL's other types | as the database writes them, as text |

A time read from a column is text in a form the same database reads back, so it can be given to a later step as a
value. SQL Server 2025's json and vector columns come as text (as SQL Server sends them to a client that does not
ask for them as such: not tried against SQL Server 2025).

## Database triggers

Choose **A database** in the trigger window: the database, the credential, the table, the column rows are taken
after (the cursor), and how often to ask. Each row after the last one seen runs once, oldest first, up to *Most rows
each time* (the rest the next time); the run's `value` is the row, and `trigger.table` and `trigger.id` say which.

```yaml
trigger:
  mysql: { credential: shop-db, table: orders, cursor: id, where: "status = 'paid'", every: 1m }
trigger:
  sqlserver: { credential: books, table: dbo.invoices, cursor: updated_at, key: id }
```

- **The cursor** is an id that grows (new rows) or the time a row is changed at (new and changed rows). An id is
  taken as unique. A time can repeat - two rows changed in the same instant - so give the rows' own `key` beside it:
  the poll then asks from the last time on and leaves out the rows at that time it has run already. Without `key`,
  rows that share the last time a poll saw are not run.
- `where` keeps only the rows an SQL condition holds for (it is checked as read-only SQL; no values in it).
- `every` is 5s to 1d (1m unless it says); `max_rows` 1 to 500 (50 unless it says).
- The first poll takes nothing: it notes where the table is, so the trigger starts from when the workflow is turned
  on. What the polls have seen is kept on the log with the runs they start, in one write: a restart or a node's loss
  neither runs a row twice nor passes one by, and in a cluster one node asks at a time. A poll that fails keeps what
  was seen, says why in the run history once, and the next one asks again from the same place.
- Each poll only reads (as `read_only: true` does). A row deleted is not seen; a row changed twice between two polls
  runs once, as it is then.

## Database credentials

| Kind | Fields |
|---|---|
| `mysql` (MySQL and MariaDB) | `host`, `port` (3306), `database`, `username`, `password`, `tls`, `ca`, `certificate` |
| `sqlserver` | `host`, `port` (1433), `database`, `username`, `password` (a SQL Server user, not Windows sign-in), `tls`, `ca`, `certificate` |
| `postgres` | `url` (`postgres://host:port/database`), `username`, `password`, `tls`, `ca` |

`tls` is `require` unless it says: TLS, the server's certificate checked against the system's roots, or against `ca`
(PEM). `certificate` (PEM) trusts the server's own certificate as it is, whatever name it carries - for a server with
a certificate of its own making; it is still checked that the server holds its key. SQL Server takes `strict` too
(TLS before anything else: TDS 8, SQL Server 2022 and later). `disable` sends everything unencrypted - on SQL Server
the password too, only lightly disguised: only on a network you trust.

Not yet: SQLite files, Oracle, DB2 and other databases; SQL Server's Windows (Kerberos) and Microsoft Entra
sign-in, named instances found by name (give the port), and an availability group's read-only routing; MySQL sign-in
other than `caching_sha2_password` and `mysql_native_password`, and a client certificate; a pool of connections (each
step opens its own).
