# How OpenDuct is built

## The whole picture

![OpenDuct's parts: where events come from and the edge - machines, sensors and robots over OPC UA, Modbus,
BACnet/IP, MQTT 3.1.1 and 5, CAN, serial lines and ROS 2 through rosbridge - on the left; the broker in the middle with its topics - your
data, a pipeline's output and its rejected messages, each workflow's trigger events, its run log and CatchErr - and
the cluster and tiered storage under it; pipelines, workflows, the studio, what it records and where it runs on the
right](images/architecture/overview.png)

One program holds every part (with `openduct-python` beside it for Python steps), and needs no other service. Events
come in from Kafka clients, webhooks, apps, HTTP APIs, databases' changes, business systems, schedules, forms and
chats - or from machines, robots and sensors: MQTT 3.1.1 and 5, OPC UA, Modbus over TCP or a serial line, BACnet/IP, a
CAN bus, serial lines, and ROS 2 robots through rosbridge ([where events come from](#where-events-come-from)). At the
edge, a gateway running the same program keeps them on local topics while its link is down. Everything lands on a topic first. Pipelines read a topic and write another (or another
system); workflows read their trigger topic, keep each run's steps in its journal as they end, and write each run to
their run log, and a failed run's record to CatchErr. The studio shows both. In a cluster each partition is kept by
three nodes (`--replication-factor`) and every node runs the studio; old segments can live in S3.

## What crosses the network

The picture above shows the parts. This one shows where each thing is: what sits in your own network, what OpenDuct
does itself, and what is reached outside - only when a step calls it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/architecture/network-dark.svg">
  <img src="images/architecture/network-light.svg" width="100%" alt="Three panels, left to right. Your network: Kafka clients; devices and robots (MQTT 3.1.1 and 5, OPC UA, Modbus, BACnet, CAN, serial lines, ROS 2 through rosbridge); databases (MySQL, SQL Server, PostgreSQL, MongoDB); files (a folder, SFTP, FTP, S3-compatible stores); internal APIs, MCP servers and mailboxes; models on your machines (Ollama, LM Studio). OpenDuct, one program: triggers (webhook, schedule, form, chat, mail, app, topic, table rows, new files) write to the broker, whose topics are on disk and written before anything is done with them; the broker feeds workflows (steps, formulas, agents, code steps in a process of their own) and pipelines and connectors; workflows pass requests to a model through masking, where e-mail addresses, numbers and keys of a known shape are replaced; the studio (canvas, runs, credentials kept sealed, audit log) sits beside the workflows and is reached from a browser. Outside, only when a step calls it: online apps and model providers. Kafka clients read and write the broker. Workflows read and write databases, files, internal APIs, MCP servers and mailboxes, and call online apps. Databases feed pipelines; pipelines read devices and robots and write back to them. Masked requests go to model providers and to models on your machines.">
</picture>

- **Nothing leaves by itself.** OpenDuct reaches an online app or a model provider when a step of a workflow calls
  it, with the credential that step names. Requests to a model are masked first, to a model on your own machines
  too, unless the installation turns that off ([what a model is sent](security.md#what-a-model-is-sent)).
- **Your network is closed until it is opened.** A workflow reaches an address on the machine's own network only
  when OpenDuct is started with `--allow-private-network`. Commands, a browser and a desktop for computer use are
  each off until the admin names them ([what OpenDuct does](capabilities.md#on-your-own-network)).
- **Code steps are kept apart.** The built-in JavaScript and Python run in a process with no files, network or
  credentials. Steps on the machine's own Python or Node.js run in a process of their own, kept from OpenDuct's
  files on Linux; elsewhere they need the admin's word ([code steps](studio/code-steps.md)).
- **Secrets are files or sealed.** Credentials are sealed when they are kept and never shown back; OpenDuct's own
  secrets are read from files ([deployment](deployment.md#secrets-are-files)).

## Where events come from

A pipeline's connector reads from a system, or writes to one, or both; each is a source or a sink in
`openduct-connect`, in a folder of its own under `crates/openduct-connect/src/`. The readers of MQTT 3.1.1 and 5,
Modbus, BACnet, CAN, serial lines and ROS 2, and of PostgreSQL's and MySQL's change streams, are also run on random,
broken input by the hostile-input tests (`openduct-hostile`).

| Kind | Connector | Speaks | Reads | Writes |
|---|---|---|---|---|
| Devices and machines | [`mqtt`](connectors/mqtt.md) | MQTT 3.1.1, or MQTT 5 with its properties as headers; TCP or TLS | yes | yes |
| | [`opcua`](connectors/opcua.md) | OPC UA: values subscribed to, each change one message | yes | |
| | [`modbus`](connectors/modbus.md) | Modbus TCP, or Modbus RTU on a serial line; registers read on a schedule | yes | |
| | [`bacnet`](connectors/bacnet.md) | BACnet/IP over UDP: ReadProperty, ReadPropertyMultiple, WriteProperty | yes | yes |
| | [`can`](connectors/can.md) | A CAN bus through Linux SocketCAN; classic and CAN FD frames | yes | yes |
| | [`serial`](connectors/serial.md) | A serial line: RS-232, or RS-485 through an adapter | yes | yes |
| Robots | [`ros2`](connectors/ros2.md) | ROS 2 topics through rosbridge (protocol 2, JSON over a WebSocket): subscribes, or advertises and publishes | yes | yes |
| Devices for agents | [`device_connect`](connectors/device_connect.md) | Device Connect over NATS (JSON-RPC 2.0): devices' events and heartbeats; calls to their functions, answered | yes | yes |
| Messaging and APIs | [`kafka`](connectors/kafka.md) | Another Kafka cluster | yes | yes |
| | [`http`](connectors/http.md), [`webhook`](connectors/webhook.md) | An HTTP API asked again and again; calls another system makes to OpenDuct | yes | |
| Databases' changes | [`postgres_cdc`](connectors/postgres_cdc.md), [`mysql_cdc`](connectors/mysql_cdc.md), [`mongodb_cdc`](connectors/mongodb_cdc.md) | Every change to tables or collections, as it is made | yes | |
| Business systems | [`salesforce`](connectors/salesforce.md), [`servicenow`](connectors/servicenow.md), [`snowflake`](connectors/snowflake.md) | Their records and tables | yes | yes |
| Search and storage | [`elasticsearch`](connectors/elasticsearch.md), [`s3`](connectors/s3.md) | An index; files in S3-compatible storage | | yes |

A device on the studio's own machine or network - a serial port, a CAN interface, a PLC, a robot's rosbridge - is
reached only when OpenDuct is started with `--allow-private-network` ([this machine's own
network](connectors.md#this-machines-own-network)); on the command line, `openduct pipeline run` always may. Nothing
of ROS is needed to build or run OpenDuct: the robot's side runs `rosbridge_server`. CAN needs Linux.

## When something fails

![What happens when a workflow step fails (stored first, tried again, a 429 waited out, an AI answer checked against
its schema, then on_error, undo steps and CatchErr, then run again); why a repeat is safe (stored before it counts,
duplicates passed by, order by key); and what happens when an outside system is down, for a workflow's step, a
pipeline's connector, an app trigger or the edge, and when nothing happens at
all](images/architecture/failures.png)

Each answer in this picture is what the program does today; the pages behind it say more:
[what a step does when it fails](studio.md#steps), [running workflows](studio.md#running),
[a run cut short](studio/runs.md#a-run-cut-short-and-run-again), [undoing what was done](studio/flow-control.md),
[connectors' delivery](connectors.md#delivery), [the file store](storage.md) and [a cluster](cluster.md).

## The protocol and the store, kept apart

OpenDuct keeps two things apart: speaking the Kafka protocol, and keeping data safe. The broker turns requests
into calls on a `Store`; a store keeps the log and knows nothing about the network. A new kind of storage is a
new `Store`, with no change to the protocol side.

| Who calls | Crate | Key files | What it does |
|---|---|---|---|
| Kafka clients, over TCP (TLS when given) | `openduct-broker` | `server.rs`, `security/` | Frames, limits, sign-in and access rules, dispatch |
| | | `handlers.rs`, `handlers/` | One function per Kafka API |
| | | `groups.rs` | The consumer-group coordinator |
| | | `client.rs` | A small client for the CLI and the node's workflows |
| The broker | `openduct-storage` | `store.rs`, `memory.rs`, `file/` | The `Store` trait, the in-memory store, the file store (segments, recovery) |
| | | `batch.rs`, `partition.rs` | Record batches checked, the per-partition index |
| A person at a terminal | `openduct` | `main.rs` | `start`, `serve`, `topic`, `send`, `read`, `pipeline`, `workflow`, `app`, `packages`, `cluster`, `health`, `user` |
| A browser, over HTTP or HTTPS | `openduct-studio` | `lib.rs` | The studio's server and API; workflows run by `openduct-flow`, which reads and writes the broker's topics |

## Crates

| Crate | What it holds |
|---|---|
| `openduct-storage` | The `Store` trait, record-batch parsing and checking (`batch.rs`), the records inside a batch and their codecs (`records.rs`, `codec.rs`), the per-partition index with the idempotent-producer and transaction rules (`partition.rs`), a topic's settings (`settings.rs`), compaction (`compact.rs`, and the file store's `cleaner.rs`), the in-memory store and the file store. No networking, no async. |
| `openduct-raft` | Replication: Raft groups (the controller, and one per partition), their logs on disk with one shared flusher, the state machines and their hard-link snapshots, the multiplexed connections between brokers with their mutual TLS (`tls.rs`), the cluster's feature levels (`features.rs`), tiered storage to S3 (`tier/`), and the replicated `Store` the broker serves in a cluster. |
| `openduct-broker` | The TCP server, the request handlers, the group coordinator, the transaction coordinator (`handlers/transactions.rs`), sign-in, access rules and quotas (`security/`), metrics, and a client (`client::Shared`: one set of connections for a node's workflows). Async on Tokio. |
| `openduct-registry` | The schema registry: Confluent's REST API for Avro, JSON Schema and Protobuf, its compatibility rules, and its records kept in the compacted topic `_schemas` ([schema registry](registry.md)). |
| `openduct-value` | The values a message carries: JSON in and out, numbers, times. |
| `openduct-expr` | CEL expressions with OpenDuct's limits on time, size and depth, and the reader of `{{ }}` formulas into the same tree ([expressions](expressions.md)). |
| `openduct-pipeline` | Pipeline files: what each message becomes; secrets named as `secret:NAME` ([pipelines](pipelines.md)). |
| `openduct-connect` | The connectors, each a source, a sink or both: devices (`mqtt` with MQTT 3.1.1 and 5, `opcua`, `modbus`, `bacnet`, `can`, `serial`), robots (`ros2`, through rosbridge), devices on Device Connect (`device_connect`, over NATS, with its own NATS client), `kafka`, `http`, `webhook`, databases' changes (`postgres_cdc`, `mysql_cdc`, `mongodb_cdc`), business systems (`salesforce`, `servicenow`, `snowflake`), `elasticsearch` and `s3`; `limits:` on every connector that writes to a device (`device_limits`), and the private-network rule (`reach`) ([where events come from](#where-events-come-from), [connectors](connectors.md)). |
| `openduct-flow` | Workflows: triggers and steps, read, checked and run; the runner that reads a workflow's topic, each run's journal and history; AI steps and agents, with masking and money caps; kept cases and goals; traces and lineage; and the apps' engine (`app_files`) that runs every [app](apps.md) from its definition. |
| `openduct-script` | Code steps: built-in JavaScript and Python (pure Rust; Python runs in `openduct-python`), each script in a process with no files, network or credentials; and steps on the machine's own Python and Node.js with their packages (`runtimes/`), kept from OpenDuct's files on Linux ([code steps](studio/code-steps.md)). |
| `openduct-studio` | The studio's HTTP(S) server and API: accounts, workspaces, roles and API tokens, credentials sealed with the cluster's key, webhooks, forms and chats (also served over A2A), runs and their history, the installation's API, embedding, and the apps' sign-ins ([studio](studio.md)). |
| `openduct-hostile` | Random mutation of input, for the tests of every reader of untrusted bytes. |
| `openduct` | The command-line tool. |

`ui/` is the studio's page (React); `npm run build` writes `ui/dist`, which `openduct-studio` builds into the program.

## A request's life

1. **Accept.** The server accepts a connection if one of `--max-connections` slots is free. Otherwise the
   connection waits for one. An address that already holds 1,000 connections, or that is kept out after failed
   sign-ins, is refused before any TLS handshake.
2. **Frame.** It reads the 4-byte size and refuses anything over `--max-request-mib` before reading further. The
   size is then reserved from the broker-wide request budget (`--max-request-memory-mib`), whole. When the budget
   is spent, reading waits, so request memory never grows past it. Requests cannot deadlock one another: none
   holds part of the budget while waiting for more. The body must arrive within `--request-read-timeout-secs`.
3. **Decode.** It reads the request header, checks the API and version against the supported list, and decodes
   the body. A list, string or byte string that claims more entries or bytes than the request holds is refused
   before memory is reserved for it. Anything malformed closes that one connection.
4. **Sign in and authorize.** With security on, nothing but ApiVersions and the sign-in itself is served before
   the client proves who it is (a TLS client certificate, SCRAM, PLAIN over TLS or OAUTHBEARER). Each request is then
   checked against the access rules, and a principal over its quota has its answers held back
   ([security](security.md)).
5. **Handle.** A handler does the work. Store calls run on Tokio's blocking pool, because they may wait on the
   disk, so a slow disk never stalls the network threads.
6. **Answer.** Answers on a connection go back in the order the requests arrived, as the protocol requires. A
   client that stops reading its answers is closed after `--idle-timeout-secs`.

## Producing and fetching

A Produce's records field holds one or more record batches. The broker splits them, checks each header (format,
CRC, record count, producer fields) and hands each batch to the store whole. The store assigns the base offset and
the leader epoch (as a Kafka leader does: 0 for a broker on its own, the Raft term of the leader in a cluster), writes
the batch, and remembers where it is. A Fetch reads the batches back and concatenates them into the answer. Records
are never decoded or re-encoded on the way through. That is why compressed batches cost the broker nothing, and why
a consumer receives the records exactly as the producer sent them.

Each append bumps a counter on a `watch` channel. A Fetch waiting for data waits on that counter, its deadline and
the broker's stop signal, whichever comes first. No polling loop runs.

## The partition index

Each partition keeps a small index entry per batch: base offset, record count, leader epoch, size, newest
timestamp, producer fields, and where the batch is (in memory, or segment and position on disk). Reads, offset lookups by time, and
retention all use the index. The idempotent-producer state (each producer's epoch and last five batches) lives
there too, and the file store rebuilds it from the log on open.

## The file store

Covered in [storage.md](storage.md):

- segments of checksummed frames;
- `fsync` before acknowledging;
- recovery that cuts off only an unacknowledged torn tail, and refuses to open on any other damage;
- atomic settings files;
- one process per directory, enforced by a lock;
- retention by whole segments;
- topic deletes by one atomic rename.

## Consumer groups

The coordinator (`groups.rs`) is a state machine per group: Empty, PreparingRebalance, CompletingRebalance,
Stable. A tick every 100 ms runs it:

- it expires members whose session ran out;
- it completes joins when every known member has rejoined, or the rebalance timeout has passed;
- it applies the initial rebalance delay for new groups.

Members waiting in a join or sync are never expired mid-rebalance. Membership is in memory. Committed offsets go to
the store, so the file store keeps them across restarts.

## Workflows on a node

Each workflow that is on reads its trigger's topic as a consumer group of its own, on every node: the nodes share its
partitions. On a node:

- **Several runs at once.** A workflow has up to `runs_at_once` runs going (10 unless it says, 1 to 50). Records with
  the same key in a partition run one after another, in order; others at once. With `runs_at_once: 1` each record
  runs after the one before.
- **Nothing lost.** A run is kept in the workflow's history (and its record sent to CatchErr when it failed) before
  its place is committed, and a partition is committed only up to the first record whose run has not finished. A crash
  never skips a run.
- **Runs pick up where they were.** Each step that acts outside is written to the workflow's journal topic
  (`<id>.steps`) as it ends. A run cut short by a crash or a lost node runs again from the step that was going; the
  steps that had ended are not done again ([a run cut short](studio/runs.md#a-run-cut-short-and-run-again)).
- **A few connections, however many workflows.** The node's workflows share its connections to the cluster
  (`client::Shared`): calls borrow one of 16 clients, joins one of 64 of their own (a new group waits a few seconds to
  settle), and every workflow waiting for records waits in one request, answered as soon as any of its partitions has
  some. Readers of the same partition share its place in that request.
- **Runs kept together.** Each run's history (and its CatchErr record) is written through the node's shared writer:
  whatever every workflow on the node writes at that moment goes in one request to each leader, each partition's
  messages one batch, up to 8 requests out at once.
- **Measured** (`tests/load.rs`, a laptop, one node, release build, a one-step workflow): 1,000 workflows idle at 113
  MiB, 8% of a core and 86 connections, and run about 8,000 records a second.

`cargo test --release -p openduct --features studio --test load -- --ignored --nocapture` measures how many
workflows a node holds: how long they take to start, what an idle node costs, and runs a second in a burst.

## Resting partitions

A partition with one copy - this broker, leading it - has no follower to show itself alive to and no election to
hold, so its Raft clock (heartbeats, the election timer) is stopped while it is so. It starts again the moment that
changes: a copy added, the partition moved, the leadership lost. Idle, such partitions cost next to nothing, where
each ticked five times a second before.

## Shutdown

On SIGTERM or Ctrl-C, `openduct start` stops the studio first: callers waiting for a run's answer are told it is kept
(202), and every workflow hands its runs over - the steps going end (10 s at most), each run stops before its next step
with what it did in its journal, to go on there at the next start - then commits how far it got and leaves its group,
while the broker still answers. In a cluster the broker then gives each partition it leads to a follower (10 s at most),
still answering. Then it stops accepting connections and wakes every waiting Fetch. It lets requests in flight finish
(5 s at most), stops the coordinator and retention tasks, and closes the store. That releases the data directory's lock
for the next process.

## Rules the code keeps

- **No `unsafe`.** `unsafe_code = "forbid"` in the workspace's lints, so in every crate.
- **No panics on input.** Outside tests, clippy refuses `unwrap`, `expect`, `panic!` and unchecked indexing.
  Untrusted bytes are parsed with checked reads that return errors.
- **Every resource is bounded:** request size, request memory, connections, fetch size, every wait, and partitions
  per topic.
- **No C of OpenDuct's own.** OpenDuct uses one library with C and assembly in it, ring (the cryptography for TLS,
  sign-in and signing), so every build needs a C compiler: one for the board when cross-compiling.
