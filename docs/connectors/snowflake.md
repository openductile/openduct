# The `snowflake` connector

## From snowflake

The rows of one Snowflake table or view as they are added or changed, through Snowflake's SQL API. Nothing is
installed in Snowflake: a user who may read the table, and a warehouse to run the queries, are enough.

The pipeline asks on a schedule (`every`), in the order of a column that grows with each change (`track`: an
`UPDATED_AT` time, a sequence number), then of a unique column (`id`) for rows with the same `track` value. Its
position is the last row's values of those two columns, so a restart neither skips nor repeats a row, even among
rows changed at the same moment. A large backlog is read 1,000 rows a query without waiting. A row whose `track`
or `id` is NULL is not read, and Snowflake does not show a deleted row.

Each row is one message, keyed by table and id (`ORDERS/1042`), with the column names as Snowflake keeps them and
values as plain JSON: numbers exact, dates and times in ISO 8601 (`TIMESTAMP_TZ` with its offset, `TIMESTAMP_NTZ`
without one), `VARIANT`, `OBJECT` and `ARRAY` values as JSON, and binary as hex:

```json
{"op":"upsert","table":"ORDERS","before":null,"after":{"ORDER_ID":1042,"CUSTOMER":"Ada","TOTAL":48.50,"UPDATED_AT":"2026-11-15T09:46:40","DETAILS":{"lines":2}}}
```

The `snowflake-table` header names the table.

| Setting | Default | Meaning |
|---|---|---|
| `account` | required | The account identifier, as in the account's address: `myorg-myaccount` (or a locator with its region, `xy12345.us-east-2.aws`). |
| `user`, `private_key` | none | Key-pair sign-in: the user, and the private key whose public half is set on the user (PEM, unencrypted): `file:/etc/openduct/snowflake.p8`. |
| `token` | none | Instead: a programmatic access token, or an OAuth token: `secret:SNOWFLAKE_TOKEN`. |
| `warehouse`, `database`, `schema`, `role` | the user's defaults | Where the statements run, as `SHOW` lists them (usually in upper case). |
| `url` | `https://<account>.snowflakecomputing.com` | Another address for the account, such as its private link. |
| `table` | required | The table or view: `ORDERS`, or `SHOP.PUBLIC.ORDERS`. |
| `track` | required | The column that grows with each change. |
| `id` | none | A unique column for rows with the same `track` value. Without it, `track` must itself be unique, as a sequence is. |
| `columns` | every column | The columns to read: `[ORDER_ID, STATUS]` (`track` and `id` are always read). |
| `where` | none | More of the `WHERE`, conditions only: `STATUS = 'paid'`. |
| `every` | `1m` | How often to ask (at least `5s`; each query runs on the warehouse). |

A refused sign-in, or a table or column that is not there, stops the pipeline with Snowflake's reason. A key-pair
sign-in is renewed before its hour ends, and a query still running after 45 seconds is waited for.

```yaml
name: orders-in
from:
  snowflake:
    account: myorg-myaccount
    user: READER
    private_key: file:/etc/openduct/snowflake.p8
    warehouse: REPORTING
    database: SHOP
    schema: PUBLIC
    table: ORDERS
    track: UPDATED_AT
    id: ORDER_ID
to:
  topic: orders-from-warehouse
```

## To snowflake

Writes each message as a row of one Snowflake table, many rows a statement, through Snowflake's SQL API. The
message is the row: a JSON object of its fields by column name (matched as Snowflake matches an unquoted name, so
`order_id` is `ORDER_ID`). Each value is cast to its column's type: numbers, `true` and `false`, and dates and
times as ISO 8601 text; any JSON into a `VARIANT`, `OBJECT` or `ARRAY` column.

- `insert` (the default) adds a row for every message.
- `merge` changes the row whose `match` columns have the message's values, or adds one: a message written again
  changes the same row. Messages of one key in the same batch are folded together in order.

A field the message leaves out is left as it is (a new row gets the column's default); a field that is `null` is
written as NULL. Each statement carries a request id, so one sent again after an answer is lost is not run twice.

A row Snowflake refuses (a value not of its column's type, too long, NULL where a value is required) goes to
`on_error.topic` with Snowflake's reason, and the other rows are written. So does a message that is not a JSON
object, that has a field the table has no column for, or that lacks a `match` column. A table that is not there,
or a user not allowed to write it, stops the pipeline. The user needs `SELECT` on the table as well as `INSERT`
(and `UPDATE` to merge): the pipeline reads the table's columns before it writes.

| Setting | Default | Meaning |
|---|---|---|
| `account`, `user`, `private_key`, `token`, `warehouse`, `database`, `schema`, `role`, `url` | | As for reading. |
| `table` | required | The table: `ORDERS`, or `SHOP.PUBLIC.ORDERS`. |
| `mode` | `insert` | `insert` or `merge`. |
| `match` | required to merge | The columns a row is found by: `ORDER_ID`, or `[ORDER_ID, LINE]`. |

```yaml
name: orders-out
from:
  topic: orders-clean
to:
  snowflake:
    account: myorg-myaccount
    user: LOADER
    private_key: secret:SNOWFLAKE_PRIVATE_KEY
    warehouse: LOADING
    database: SHOP
    schema: SALES
    table: ORDERS
    mode: merge
    match: ORDER_ID
on_error:
  topic: orders-refused
```

The [sales-warehouse example](../../examples/pipelines/sales-warehouse) loads a shop's orders for its sales reports.
