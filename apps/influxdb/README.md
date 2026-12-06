# InfluxDB

Time series in your own [InfluxDB 3](https://www.influxdata.com/products/influxdb/) (Core or Enterprise): write
readings as line protocol, and read them back with SQL.

## Source

Written by hand from InfluxData's API description for InfluxDB 3 Core,
`api-docs/influxdb3/core/influxdb3-core-openapi.yaml` in <https://github.com/influxdata/docs-v2> (read 2026-12-04),
and its query guides (parameterized SQL queries and their JSON answer). Labels and descriptions are our own words.
The vendor's API reference: <https://docs.influxdata.com/influxdb3/core/api/v3/>.

## Signing in

InfluxDB runs on your own server: each credential gives its address (such as `https://influxdb.example.com:8181`),
and the app reaches only that. Make a token with `influxdb3 create token --admin` (or, in Enterprise, a database
token that may write and query the databases the workflows use); it is sent as `Authorization: Bearer`.

A server on your own network is reached only when OpenDuct is started with `--allow-private-network`.

## Actions

- **Write points** (`write_lines`): points given as [line protocol](https://docs.influxdata.com/influxdb3/core/reference/syntax/line-protocol/),
  one a line (`home,room=kitchen temp=21.5 1796371200`), into a database - InfluxDB makes the database when it is
  new. The timestamps' unit is worked out from their size unless `precision` says (`second`, `millisecond`,
  `microsecond`, `nanosecond`). By default the good lines are written when some are refused, and the step fails
  naming the first refused line; `all_or_nothing` writes none then.
- **Read with SQL** (`query_sql`): an SQL query on a database; each row is a record of its columns. Values from an
  event go in `params` and are named `$name` in the query, never pasted into it.

## Not done

- The v1 and v2 compatibility endpoints (`/write`, `/api/v2/write`, `/query`), InfluxQL queries, and InfluxDB 2.x
  (Flux): this app speaks InfluxDB 3's own API.
- Databases, tables, tokens, caches and the processing engine's plugins: the server's administration, done with
  `influxdb3` itself.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): made-up values in the shape InfluxDB's API description and
guides give.

```sh
openduct app check apps/influxdb --bar 80
openduct app test apps/influxdb
```
