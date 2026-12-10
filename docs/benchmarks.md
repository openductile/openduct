# Benchmarks

`cargo xtask bench` measures the broker, pipelines and workflows on the machine it runs on and prints Markdown
tables. Every figure comes from that run: nothing is written by hand, and the inputs are a fixed function of each
record's number, so two runs write the same bytes.

```
cargo xtask bench                          # everything, with --fsync always (the default)
cargo xtask bench broker latency --fsync both
cargo xtask bench pipeline --quick         # fewer records, shorter runs
```

The task builds `openduct` in release, starts a broker of its own on a free port and an empty data directory for each
scenario (under the target directory), runs the scenario's test, and stops the broker. Each table is preceded by the
commit, the operating system, the core count and the load average at the time. A number taken while the machine is
busy with other work is low: compare runs taken at a similar load.

| Scenario | What it does | Table |
|---|---|---|
| `broker` | Producers on 8 connections (1 for one partition) write for 5 s - 200 B and 1 KiB records, 1, 8 and 32 partitions, 1,000 records per partition per request and one at a time - then every record is read back | produce rec/s and MB/s, p50 and p99 per request, the broker's cores, consume rec/s and MB/s, the broker's memory |
| `latency` | One connection writing one 200 B record at a time, each acknowledged by every replica | the same table, one row: p50 and p99 are the round trip of one record |
| `pipeline` | 1,000,000 JSON log lines of 200 B in 8 partitions, then 1 and 8 copies of `openduct pipeline run` keeping WARN and ERROR and taking three fields | lines/s, MB/s in, the pipelines' and the broker's cores, memory per copy |
| `workflow` | One workflow with a quick step working through 20,000 records waiting on its topic, at `runs_at_once` 10 and 50, without keys and with 100,000 device keys | runs/s, the node's cores and memory |
| `micro` | One thread, no broker: parsing a line, a typed parse of only the fields used, and whole pipelines (log JSON at 200 B and 1 KiB, plain text with patterns, IoT JSON) | ns and messages per second per core |

`--fsync always` flushes every write to disk before it is acknowledged; `--fsync never` leaves it to the operating
system. On macOS a flush that reaches the disk (`F_FULLFSYNC`) takes milliseconds, so `always` there is far slower
than on Linux: measure on the machine you will run on.

## By hand

Each scenario is an ignored test, and can be run against any broker:

```
BENCH_BROKER=127.0.0.1:9092 BENCH_BROKER_PID=<pid> \
  cargo test --release -p openduct-broker --test bench_broker -- --ignored --nocapture --exact broker_throughput
```

| Test | Settings |
|---|---|
| `openduct-broker` `bench_broker` `broker_throughput` | `BENCH_SIZES` (200,1024), `BENCH_PARTS` (1,8,32), `BENCH_BATCH` (1000,1), `BENCH_CONNS` (8), `BENCH_SECS` (5), `BENCH_KEYS` (0, or a number of device ids to key by) |
| `openduct-broker` `bench_broker` `watch_topic_fill` | `BENCH_TOPIC`, `BENCH_TARGET` records, `BENCH_WAIT_SECS` (240): the rate at which something else - a log shipper, a Kafka tool - fills a topic |
| `openduct` `bench_pipeline` `pipeline_throughput` | `BENCH_PARTS` (1,8,32), `BENCH_COPIES` (1,4,8), `BENCH_RECORDS` (1000000), `BENCH_KIND` (`log` or `iot`) |
| `openduct` `bench_workflow` `one_workflow_throughput` | `BENCH_RUNS` (20000), `BENCH_CASES` (`runs_at_once:keys`, comma-separated), `BENCH_START_ARGS` (more `openduct start` flags) |
| `openduct-pipeline` `bench_micro` `pipeline_work_per_message` | none |

`BENCH_BROKER_PID` is only for the broker's CPU and memory columns; without it they read 0.
