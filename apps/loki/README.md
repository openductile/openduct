# Grafana Loki

Logs in [Grafana Loki](https://grafana.com/oss/loki/), your own or Grafana Cloud Logs: counts and rates from a LogQL
metric query, and the log lines a query finds.

## Source

Written by hand from Loki's HTTP API reference, read on 2026-12-04 (`docs/sources/reference/loki-http-api.md` of
<https://github.com/grafana/loki>, shown at <https://grafana.com/docs/loki/latest/reference/loki-http-api/>):
authentication by deployment (none for a single tenant, `X-Scope-OrgID` for several, HTTP basic with the instance id
and an access policy token for Grafana Cloud), `GET /loki/api/v1/query` (instant: metric queries only) and
`GET /loki/api/v1/query_range` (`query`, `limit`, `since`, `direction`), and their vector and streams answers. Labels
and descriptions are our own words.

## Signing in

- **Your own Loki**: its address (the query frontend's, such as `https://loki.example.com`) and, when it runs with
  several tenants, the tenant (`X-Scope-OrgID`). Loki itself checks no one: put it behind your own proxy or network.
- **Grafana Cloud Logs** (or Grafana Enterprise Logs): the Loki URL and the instance id (**User**) from the Cloud
  Portal, and an access policy token with `logs:read`.

## Actions

- **Count or rate from logs** (`metric_query`): a LogQL metric query at one time (now by default) - such as
  `sum by (service_name) (count_over_time({env="production"} |~ "(?i)error" [1h]))` - each series with its labels and
  value.
- **Log lines** (`log_lines`): what a LogQL log query finds over the last `since` (`1h` by default), stream by
  stream with its labels, newest first, up to `limit` lines.

## Not done

- Sending logs, labels, patterns, rules and deletes; ranges of a metric query (a matrix).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - errors per service, the same on
Grafana Cloud, error lines for a tenant, and a refusal in Loki's words.

```sh
openduct app check apps/loki --bar 80
openduct app test apps/loki
```
