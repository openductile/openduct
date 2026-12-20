# Logs, traces, lineage and metrics

What a running OpenDuct writes down about itself, and where: its logs, the trace of each workflow run, the lineage of what a run read and wrote, and metrics for Prometheus. [Deployment](deployment.md) covers running it.

## Logs

OpenDuct writes its log to stderr (`--log-format text` or `json`), where `docker logs`, `kubectl logs` and journald
pick it up, and keeps it on disk as OpenTelemetry log records: OTLP JSON Lines, each line one
`ExportLogsServiceRequest`, a file a day (UTC) named `openduct-YYYY-MM-DD.jsonl`.

- **Where**: `--log-dir` (`OPENDUCT_LOG_DIR`); by default the workspace's `logs` folder (a data directory's alone:
  its own `logs`) - `/opt/openduct/workspace/logs` in the image, on its volume, so the log outlives the container. `--log-dir none` keeps no file; `--memory` keeps none
  unless `--log-dir` is given.
- **How long**: `--log-keep-days` (`OPENDUCT_LOG_KEEP_DAYS`, 14 by default); older files are removed.
- **What a record holds**: its time, severity (`severityNumber` 1/5/9/13/17 for trace/debug/info/warn/error), the
  module as the scope's name, the message as the body, the event's fields as attributes; the resource names the
  service (`openduct`), its version and the node (`service.instance.id`, `node-<id>`).
- **Shipping it**: an OpenTelemetry Collector reads the files with its `otlp_json_file` receiver (`otlpjsonfile`
  before the name changed) and sends them on to any backend, as any other OTLP source. Checked on 2026-11-30 with
  the Collector's contrib build 0.166.0: every record of a day's file came through, 139 of 139.
- **Reading it**: the studio's Logs page (the installation's admin only) shows the newest records, filtered by level
  and text, and follows them as they come. In a cluster each node keeps and shows its own.
- **How much**: `RUST_LOG` sets the level for both, as `RUST_LOG=info,openraft=warn`.

## Traces

Each workflow run is kept as an OpenTelemetry trace: one span for the run, one for each step under it, a loop's
steps under the loop. They are files beside the log - OTLP JSON Lines in `<log directory>/traces`, each line one
`ExportTraceServiceRequest` holding one whole run, a file a day named `openduct-YYYY-MM-DD.jsonl`, kept as long as
the log (`--log-keep-days`). With `--log-dir none` no trace is kept.

- **Across systems.** A run started by a request that carries a W3C `traceparent` header (a webhook, a form, a
  chat message) goes on in that trace, under the caller's span. An HTTP step sends a `traceparent` naming its own
  span - unless the step sets that header itself - so the service it calls can go on from there. A run nobody
  handed a trace starts one. A header that is not well formed is passed over.
- **What a span holds**: the step's name, when it started and ended, its kind (`openduct.step.kind`), how many
  times it was tried (`openduct.step.attempts`), and whether it failed. An HTTP step's answer's status
  (`http.response.status_code`); an AI step's model and tokens (`gen_ai.request.model`,
  `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens`, and with a service's cache
  `gen_ai.usage.cache_read.input_tokens` and `gen_ai.usage.cache_creation.input_tokens`). The run's span has the workflow's id and name, the
  run's id, what started it and how it ended (`openduct.workflow.id`, `openduct.workflow.name`, `openduct.run.id`,
  `openduct.run.started_by`, `openduct.run.outcome`) - and, for a workflow with several triggers, the name of the one
  that started it (`openduct.run.trigger`). The resource is the log's: the service, its version, the node.
- **What a span never holds**: what a step was given or what it gave. A failed step's span says what went wrong
  (`answered 503`) without what the other system answered. The whole of it is in the run's history, on the broker.
  A Stop step's own reason is kept as its author wrote it.
- **Finding one from the other**: a run in the studio shows its trace's id; the run's span has the run's id.
- **Shipping them**: an OpenTelemetry Collector reads the files with its `otlp_json_file` receiver
  (`otlpjsonfile` before the name changed), in a traces pipeline, and sends them on to any backend:

  ```yaml
  receivers:
    otlp_json_file/traces:
      include: ["/opt/openduct/workspace/logs/traces/*.jsonl"]
    otlp_json_file/logs:
      include: ["/opt/openduct/workspace/logs/*.jsonl"]
  service:
    pipelines:
      traces: { receivers: [otlp_json_file/traces], exporters: [your-backend] }
      logs: { receivers: [otlp_json_file/logs], exporters: [your-backend] }
  ```

  Checked on 2026-11-30 with the Collector's contrib build 0.166.0 and those receivers (its `debug` and `file` exporters in place of a
  backend): four runs' files came
  through as 11 spans in 4 traces, each with its trace, its parent, its kind, its status and its attributes as
  written, with no warning.
- **Good to know**: a run that waits for a form or an approval goes on in a new trace when it is taken up again; a
  workflow run by another workflow's step is one span, the step's. In a cluster each node keeps the traces of the
  runs it ran. If the disk falls far behind, traces are dropped and the log says how many: a run never waits on it.

## Lineage

Each workflow run says, in the OpenLineage format, which data sets it read and which it wrote. The events are
files beside the log: `<log directory>/lineage`, one event a line, a file a day named
`openduct-YYYY-MM-DD.jsonl`, kept as long as the log. With `--log-dir none` none is kept.

- **Two events a run**: `START` at the time it started, and `COMPLETE` or `FAIL` at the time it ended (`RUNNING`
  for a run that stopped to wait for a form or an approval). Both name the job, the run, its inputs and outputs.
- **The job** is the workflow: namespace `openduct`, name `<the workflow's name> (<its id>)` - the id because two
  workspaces may use one name. Its `jobType` facet says `STREAMING`, `OPENDUCT`, `WORKFLOW`.
- **The run** has a UUID worked out from the workflow and the run's id, so it is the same each time it is told.
  Its facets name the engine and its version and, for a failed run, where and why (`errorMessage`) - without what
  another system answered.
- **The data sets** are those a workflow names outright: the topic it is started by and the table whose rows
  start it (inputs); a `topic` step's topic (an output); a `table` step's data table (an input when it reads, an
  output when it adds, changes or removes rows). They are named as the broker names them, a workspace's own
  beginning `w.<workspace>.` - `topics/w.<workspace>.orders`, `tables/w.<workspace>.stock` - so one workflow's
  output and another's input are the same name, which is what a lineage backend joins them by.
- **A step counts only when it ran** in that run and did not fail.
- **Not in the lineage yet**: the tables a SQL step touches and the files a storage step reads or writes (the SQL
  and the paths are not read for them), what an HTTP step or an app's step reaches, and pipelines.
- **Names only**: no record, row or value is in an event.
- **Shipping them**: the files are what OpenLineage's file transport writes - events separated by newlines - to be
  sent on to a lineage backend's API, each line as it is.
- **Checked on 2026-11-30 with Marquez 24.04**, OpenLineage's reference backend: each line of a day's file was sent
  to its `/api/v1/lineage` as written and accepted (201). It showed two workflows as jobs with their runs completed
  under the run ids given, the two topics as data sets, and joined them itself: the first workflow, its topic, the
  second workflow, its topic. A failed run was shown as failed, with its reason and nothing written.

## Metrics

`--metrics-listen 127.0.0.1:9645` (`OPENDUCT_METRICS_LISTEN`) serves metrics for Prometheus at
`http://127.0.0.1:9645/metrics`, in the text format any Prometheus-compatible scraper reads: Prometheus itself, the
OpenTelemetry Collector's `prometheus` receiver, Grafana Agent, Datadog, the CloudWatch agent. It is off unless
given.

- **Beyond this machine** it needs a token: `--metrics-token-file <file>` (`OPENDUCT_METRICS_TOKEN_FILE`), a file
  only its owner may read whose first line (16 characters or more) is the token. A scrape without
  `Authorization: Bearer <token>` is answered `401`. The metrics name topics and groups, so OpenDuct refuses to serve
  them beyond the loopback address without one (unless `OPENDUCT_ALLOW_INSECURE=true` was said on purpose). On its
  own the token travels in clear: keep the port on a private network, or behind a TLS proxy.
- **What is measured** (names follow Prometheus' conventions; where OpenTelemetry's messaging conventions name the same
  thing, the meaning matches):

| Metric | Type | What it says |
|---|---|---|
| `openduct_build_info{version,node_id}` | gauge | The running version |
| `openduct_uptime_seconds` | gauge | Seconds since the broker started |
| `openduct_connections` | gauge | Client connections open now |
| `openduct_connections_accepted_total`, `openduct_connections_refused_total` | counter | Connections accepted; refused before any request (an address over its share, or kept out after failed sign-ins) |
| `openduct_sign_in_failures_total` | counter | Failed SASL sign-ins |
| `openduct_requests_total{api}`, `openduct_request_failures_total{api}` | counter | Requests by Kafka API; those that could not be answered |
| `openduct_request_duration_seconds{api}` | histogram | From a request read to its answer ready: a Produce until its batches are on the device, a Fetch including its long poll |
| `openduct_produced_bytes_total`, `openduct_fetched_bytes_total` | counter | Record batch bytes written and read |
| `openduct_partition_log_end_offset{topic,partition}`, `openduct_partition_log_start_offset{topic,partition}` | gauge | The high watermark and the first offset kept, by partition this broker leads |
| `openduct_consumer_group_lag{group,topic,partition}` | gauge | Messages a group has still to read, for the groups this broker coordinates |
| `openduct_partitions_led` | gauge | Partitions this broker leads |
| `openduct_partitions_without_leader` | gauge | Partitions with no leader now (none on a single broker): nothing can be written to them until one is chosen |
| `openduct_ready`, `openduct_partitions_held`, `openduct_partitions_pending`, `openduct_partitions_not_started`, `openduct_partitions_recovering`, `openduct_partitions_behind` | gauge | In a cluster only: whether this broker can be relied on (1 when it has joined and every partition it holds is started, led and level with its leader), and why not - the copies it holds, waits for, could not start, is rebuilding and that are behind their leader. In a cluster `openduct_partitions_without_leader` is also given for the partitions held here |
| `openduct_workflow_goals_total{result}` | counter | `openduct start` only: runs of workflows with a goal, by `met`, `missed` and `not_measured` |
| `openduct_workflow_runs_total{outcome}`, `openduct_workflow_run_duration_seconds` | counter, histogram | `openduct start` only: workflow runs by how they ended (`done`, `skipped`, `failed`) and how long they took |
| `openduct_ai_calls_total`, `openduct_ai_tokens_total{kind}` | counter | `openduct start` only: AI calls answered and the tokens models reported (`prompt`, `completion`) |
| `openduct_catcherr_held{state}`, `openduct_catcherr_oldest_seconds{state}` | gauge | `openduct start` only: failed records CatchErr holds, `held` (to be tried again) and `review` (for a person), and how long the oldest has waited since it first failed - over the workflows whose tries this node keeps, no workflow named ([trying failed records again later](studio/runs.md#trying-failed-records-again-later)) |

Workflow metrics are totals: no workspace, workflow or model is named, so they tell no workspace about another; a
workflow's own figures are in the studio. In a cluster each broker reports the partitions it leads and the groups it
coordinates, so summed across brokers each counts once.

A Prometheus scrape of a broker beyond this machine:

```yaml
scrape_configs:
  - job_name: openduct
    authorization:
      credentials_file: /etc/prometheus/openduct.token
    static_configs:
      - targets: ["broker-1:9645", "broker-2:9645", "broker-3:9645"]
```

Worth an alert: `openduct_partitions_without_leader > 0` for more than a minute; a group's
`openduct_consumer_group_lag` growing for minutes; a jump in `openduct_sign_in_failures_total` or
`openduct_connections_refused_total`; `openduct_workflow_runs_total{outcome="failed"}` rising.
