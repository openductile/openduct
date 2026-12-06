# Netdata

A server's [Netdata](https://www.netdata.cloud) Agent: the latest value of every metric or those picked by name (disk
space, CPU, memory ...), one chart over a period, the alerts raised now, and the server's details.

## Source

Written by hand from the Agent's API reference - `src/web/api/netdata-swagger.yaml` in
<https://github.com/netdata/netdata> (read on 2026-12-04;
<https://learn.netdata.cloud/docs/developer-and-contributor-corner/rest-api>) - and, for the shape of
`allmetrics`' JSON, its source (`src/web/api/v1/api_v1_allmetrics.c`). Labels and descriptions are our own words.

## Signing in

- **Address**: the Agent's, such as `http://server1.home.example:19999`. The Agent's data API is open by default,
  limited by its own `allow dashboard from` setting in `netdata.conf`; keep it on your own network, where OpenDuct
  reaches it only when started with `--allow-private-network`. An Agent with Netdata Cloud's bearer protection turned
  on is not reached (its tokens come only through Netdata Cloud).

## Actions

- **Latest values** (`latest_metrics`): every chart, or those `charts` picks with Netdata's patterns (`disk_space.*`
  for each mounted disk, `system.cpu system.ram`), in no set order: `id`, `name`, `family` (a disk's mount point),
  `units`, `last_updated` and `dimensions` by id (`dimensions.used.value`, `dimensions.avail.value`).
- **A chart over a period** (`read_chart`): one chart over the last `seconds` (600 when empty), in `points` (1 when
  empty), each the `group` (`average` when empty, or `min`, `max`, `sum`, `median`): `labels` (`time` and the
  dimensions) and `data` (one list a point).
- **Alerts raised** (`list_alerts`): those in WARNING or CRITICAL now, or every one set up with `all`: `name`,
  `chart`, `family`, `status`, `value`, `value_string`, `units`, `info`.
- **The server's details** (`get_info`): `version`, `os_name`, `kernel_version`, `architecture`, `virtualization`,
  `container`, `labels`, and `alarms` (how many normal, warning, critical).

## Not done

Netdata Cloud's API, the v2 and v3 queries across several nodes, functions, alert silencing and configuration.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a disk's latest values, the CPU's
hour, a chart that is not there, an alert raised, and the server's details.

```sh
openduct app check apps/netdata --bar 80
openduct app test apps/netdata
```
