# Test results

What CI runs on every pull request, what is run before a release, the broker's test suites one by one with what each
covers, and what has been measured. Throughput and latency are measured by `cargo xtask bench` ([benchmarks](benchmarks.md)).

## What runs, and when

**On every pull request** (`.github/workflows/ci.yml`): format and lint (clippy, warnings refused) and the unit
tests of the crates the change can reach, on Linux and macOS; builds for 64-bit ARM, 32-bit ARM and static Linux; the
programs run on older Linux; the studio's page checked, tested and built; the container image built and run, with a
JavaScript and a Python step; Docker Compose, Kubernetes and the OpenTofu setup; fuzzing, half a minute a target;
licences and advisories. A change to documents alone runs the tests that read the documents.

**Before each release**, started by hand on `main` (Actions -> CI -> Run workflow, with `full` ticked): all of the
above, and every integration test - the end-to-end tests over TCP, the cluster and restart drills, every
template checked and test-run on its own sample - in four shards on Linux, the doc tests, and the release builds.
The run is in this repository's Actions, under CI, and a release is tagged only from a commit whose full run passed.
A test that starts a cluster of brokers and fails on a busy machine is tried again, up to twice, and a test that
passed only on a second try is named as flaky in the run's summary (`.config/nextest.toml`).

**Apps**: `openduct app test` runs every app's recorded exchanges with no account and no network.
Anyone can run it from a checkout.

The release workflow itself builds and signs; it runs no tests.

## The broker's suites, one by one

What each suite covers. `cargo test -p openduct-storage -p openduct-broker -p openduct-raft -p openduct-hostile
-p openduct-value` runs the first table, and `cargo test -p openduct --features studio,pipelines --test cli --test
cluster --test kafka --test studio_cluster --test start --test runs_at_once` most of the second; the numbers of
tests and their times are whatever a run of them prints.

### Storage, broker and replication

| Suite | What it covers |
|---|---|
| `openduct-storage` unit tests | Record batches and their checks; the partition index; idempotent producers; the file store's segments, `fsync`, recovery from torn writes and damage in place, interrupted creates and deletes, retention |
| `openduct-broker` unit tests | Framing, request limits, each API's encoding and decoding, the group coordinator's states |
| `broker/e2e` | Over TCP with an independent Kafka client (rskafka): create, list, delete; produce and fetch; long polls; durability across restarts; consumer groups and commits; idempotent retries; hostile frames |
| `broker/security` | TLS 1.3, SCRAM-SHA-256/512, OAuth bearer tokens, client certificates, PLAIN over TLS only, access rules that deny by default, quotas |
| `broker/configs` | DescribeConfigs, IncrementalAlterConfigs and AlterConfigs: what can change (retention by time and by size, the largest batch, the cleanup policy, timestamps, copies in sync, segment time) and what is refused; a topic created with settings; a batch too large for its topic; a compacted topic read back over the wire, plain and in each of the four codecs; a record without a key refused |
| `broker/group_admin` | DescribeGroups, ListGroups, DeleteGroups, OffsetDelete |
| `broker/partitions` | CreatePartitions: added, refused, validated only |
| `broker/routed` | A client that follows leaders across brokers |
| `broker/shared` | One set of connections for many readers and writers: readers of a partition sharing one fetch; a deleted topic failing only its own readers |
| `openduct-raft` unit tests | Raft state, membership, log storage |
| `raft/cluster` | Three brokers: writes survive a broker lost; leaders spread; brokers join and leave; partitions move while clients carry on; a broker rebuilt from an empty disk |
| `raft/admin` | Reassignments, unregistering a broker, describing the cluster |
| `raft/epochs` | Leader epochs and OffsetForLeaderEpoch after a change of leader |
| `raft/log_recovery` | The Raft log after a crash: torn tails cut, damage refused |
| `raft/quiet` | A one-copy partition's Raft clock stops at rest and starts again when it gains a copy, moves or loses its leader |
| `raft/storage_suite` | openraft's own conformance suite against OpenDuct's log store |
| `openduct-value` unit tests | Values: JSON in and out, numbers, times |
| `hostile/random` | Requests, record batches, segment files, expressions and pipeline files mutated at random with a fixed seed: nothing panics, nothing grows without bound |
| `hostile/harness` | The mutator itself |
| doc-tests | The library example in the broker's documentation compiles and runs |

### The program

| Suite | What it covers |
|---|---|
| `cli` | The commands against a running broker: topics, send, read, health |
| `registry/serve` | The schema registry over HTTP against a running broker: registered on one node and read on another, forty registrations at once through two, a token asked for, HTTPS beside a broker that asks for TLS and sign-in, the broker's users held to rules on subjects, a connection kept for several requests |
| `cluster` | `openduct serve` as a three-node cluster: status, rebalance, removing a broker; one schema registry served by all three through the loss of the broker that led its topic |
| `kafka` | Pipelines reading from and writing to another Kafka cluster (here, another OpenDuct) |
| `start` | `openduct start`: the broker and the studio come up; secrets refused from the environment |
| `runs_at_once` | A workflow's runs: many at once, in order per key, nothing skipped across a restart |
| `studio_cluster` | The studio on three nodes: the same workspaces everywhere, runs shared, schedules once, a node lost |

### A drill that can fail on a busy machine

`raft/cluster: the_first_broker_back_with_an_empty_disk_rejoins_rather_than_starting_a_new_cluster` waits 60 s for a
broker rebuilt from an empty disk to catch up. Run side by side with the file's other tests on a loaded machine it
has now and then not caught up in that time; on its own it has not failed. It is one of the tests CI tries again.

## Not in these runs

- **Connectors against real services** (PostgreSQL, MySQL, MongoDB, MQTT, OPC UA, Modbus, Kafka, Elasticsearch, S3)
  need their containers: `cargo xtask services up`, then `eval "$(cargo xtask services env)"` before `cargo test`.
  Without them those tests compile and skip.
- **Fuzzing** runs in CI with cargo-fuzz, on every target in [fuzz](../fuzz/README.md).
- **Apps** are tested by their recorded exchanges: `openduct app test` (above). Whether an app has also been run
  against a live account is in its README.

## Measured

| What | Result | How |
|---|---|---|
| Start (2026-12-06) | The broker alone listening 11 to 14 ms after launch; `openduct start` until the studio answers, 240 to 255 ms | Release build, arm64 laptop; from starting the program to its first accepted connection |
| Idle (2026-12-06) | 10.5 MiB as a broker alone; 12.6 MiB with pipelines and connectors; 21 MiB with the studio too | As above, five seconds after the start |
| Traces read by a Collector (2026-11-30) | 11 spans in 4 traces of four runs, and 139 of 139 log records, came through with no warning | OpenTelemetry Collector contrib 0.166.0 in a container, `otlp_json_file` receivers on the log directory, `debug` and `file` exporters |
| Lineage read by a backend (2026-11-30) | Six events of three runs accepted (201); two chained workflows joined through their topic; a failed run shown failed with its reason | Marquez 24.04 in a container, each line of the lineage file sent to `/api/v1/lineage` as written |
| Binary (2026-12-06, arm64 macOS) | 13.7 MB as a broker alone; 30.4 MB with pipelines and connectors; 71.2 MB with the studio and every app too | `cargo build --release -p openduct` with `--no-default-features`, with `--features pipelines`, and with `--features pipelines,studio` |
| Workflows on one node | 1,000 workflows idle in 113 MiB, 8% of a core, 86 connections; about 8,000 runs a second in a burst (2026-11-16) | `cargo test --release -p openduct --features studio --test load -- --ignored --nocapture` |
| Resting partitions | 6,000 idle one-copy partitions on a node: from 2.5 cores to 0.5% of one (2026-11-16) | `raft/quiet`, and a node with 6,000 partitions watched with `ps` |

## Running them yourself

```sh
cargo xtask check                                  # format, lint, every test, licences
cargo test -p openduct-broker -p openduct-raft     # the broker and replication alone
cargo xtask services up && eval "$(cargo xtask services env)" && cargo test   # with the connectors' services
```
