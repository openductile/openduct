# OpenDuct

**Build AI agents and workflows on your own machine. Nothing gets lost, and your data stays with you.**

OpenDuct is one small program. You start it, open the page it shows, and draw what should happen: *when a message
arrives, read its mood, sort it, and tell the right team*. It connects to the apps a business already uses and to
any AI model you choose. It is open source under the Apache License 2.0, with no licence keys and nothing limited by a plan or a payment.

[![CI](https://github.com/openductile/openduct/actions/workflows/ci.yml/badge.svg)](https://github.com/openductile/openduct/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)

![A workflow on the canvas: a message arrives, its mood is read, it is sorted into one of four branches, and an answer goes back](docs/images/readme/canvas.png)

## What makes it different

- **It does the same thing every time.** A workflow is a file of steps, checked before it runs. Once built, it runs
  with no AI model in it, unless one of its own steps asks one.
- **It runs where your data is.** On a laptop, a server, a small device. Your records, passwords and
  conversations stay on your machine, and your own databases, files, devices and MCP servers are reached inside your
  network ([the list](docs/capabilities.md#on-your-own-network)).
- **A personal AI on your own machine.** With Ollama, the model runs on the same computer as OpenDuct: no online AI
  service is asked, and there is no AI key to pay for. NVIDIA Nemotron (`nemotron-3.5-bolt:e4b`, 7.2 GB), on a
  MacBook Pro with 16 GB, puts each new Gmail email under a label, answers questions about the inbox and about your
  own documents, naming where each answer came from, and writes a morning briefing of the news
  ([the tutorial, and how well it did](docs/tutorials/gmail-with-a-local-model.md)).
- **It is open.** OpenDuct's own code in this repository - the studio, the apps, the AI steps, clustering and
  storage - is open source under Apache 2.0. A workflow is
  a plain file. What it speaks are open standards - the Kafka protocol, MCP both ways, CEL - and the model is any
  AI service, or one on your own computer.
- **AI where it is needed, and checked.** Agents and AI steps are steps like any other. Before a request leaves for a model, the values in it with a recognisable shape - e-mail addresses, phone and card
  numbers, keys and tokens among them - are replaced by placeholders; names, free text and the contents of files go
  as they are ([what a model is sent](docs/security.md#what-a-model-is-sent)). A step can wait for a person's
  approval, and every run is kept step by step.
- **It does not lose things.** Each event is written to disk before anything is done with it. If the machine
  stops halfway, the run goes on from the step that was going when it comes back: the steps that had ended are not
  done again ([runs](docs/studio/runs.md#a-run-cut-short-and-run-again)). Nothing is skipped.
- **It is small and quick.** It idles in about 21 MiB of memory and answers a workflow in about 10 milliseconds
  ([measured below](#how-fast-and-how-small)).

[Why OpenDuct was built](docs/story.md) tells the longer story.

## A tour, in pictures

Every picture below is the real program, running on a laptop on 10 December 2026 with made-up shop data. Where a
model answers, a real model was asked.

### 1. Start from a ready-made workflow

Templates are ready-made workflows for common work - a morning brief of the support inbox, reminders for overdue
invoices, new leads sent to the right person - grouped by the kind of work: support, sales, finance, documents, AI
and more. Pick one and change it to fit.

![The templates page with Support chosen: ready-made workflows for one kind of work](docs/images/readme/templates.png)

### 2. Or draw your own

A workflow is a trigger and a list of steps. The trigger says when it starts: a webhook, a schedule, a form, a
chat, a new e-mail, a new row in a database, or an event from an app. Then you add steps.

![Adding a step: Ask AI, Embed text, Classify text, Sentiment, Extract fields, Summarise, AI agent, Agent memory, Guard a text, Transcribe audio, and the steps below them](docs/images/readme/add-step.png)

### 3. Let AI sort and read things

Classify puts a text into one of your own categories, and each category gets its own branch. Sentiment reads the
mood. Extract pulls named fields out of free text. Summarise shortens a text or a whole list of texts.

![The classify step: three categories, each with a description, and "other" when none fits](docs/images/readme/classify-step.png)

### 4. Try it before it goes live

**Preview** runs the workflow on what its trigger really gives - the newest item, or the last record it was given -
reads for real, asks the model for real, and only shows what it would have written; **Run** writes it. Each step
gets a tick and its time. Here the message was read as negative, sorted as a refund, and would have gone to the
refunds topic.

![A preview: each step ticked with its time, the path that was taken highlighted](docs/images/readme/preview.png)

### 5. Give an AI agent tools and a memory

An agent is a model that works towards a goal over several turns. You say what it may use: a web request, a few
lines of JavaScript or Python, another workflow, an app's action, another agent, an MCP server's tools, or an agent
elsewhere over A2A. It can remember each conversation, it may only run the tools you ticked, and a person can be
asked to approve the tools you choose before they run ([AI agents](docs/studio/ai-agents.md)).

![An AI agent step's tools - an HTTP request and a little JavaScript - each one that may run or asks a person first, beside the conversation it remembers](docs/images/readme/agent-step.png)

### 6. Put a chat on your site

Choose **Chat** as the trigger and the workflow gets a chat page of its own. One line of HTML puts it on your site.
Each message is a run. Other agents can reach the same workflow over A2A ([chat](docs/studio/chat.md)).

![The chat trigger: the chat's own page, the script tag for a site, a frame, and a request for your own front end](docs/images/readme/chat-setup.png)

This is the page a customer sees. The agent looked the order up with its tool before it answered, and answered
the second question from what it remembered.

<img src="docs/images/readme/chat.png" alt="A customer asks where an order is; the agent answers with its status and the day it arrives" width="560">

### 7. See what happened, step by step

Every run is kept: how long each step took, how many AI tokens it used, and exactly what the model was asked and
what it said back.

![The Runs page: every run with how it ended, the workflow, what started it, when, and how long it took](docs/images/readme/runs.png)

![One run opened: the words sent to the model, the tools it called, its answer, the model's name, tokens and time](docs/images/readme/run-steps.png)

### 8. Watch everything from one page

The dashboard shows what is on, what ran, what failed, and what needs a person. A record whose run failed is not
thrown away: it waits in **CatchErr** and runs again once the cause is fixed.

![The dashboard: workflows on, runs, success rate, records waiting, and recent activity](docs/images/readme/dashboard.png)

### 9. Connect what you already use

Apps for popular services come with it - Stripe, Shopify, HubSpot, Google Sheets, Gmail, Microsoft 365 and Slack
among them - and your own databases, files, devices and MCP servers, inside your network
([the list](docs/capabilities.md#on-your-own-network)). Each app is a definition file, not code, and there is a kit
to make one from any API's description. Databases, mail servers, file stores and AI models are credentials too. A credential is sealed when it is kept and never shown back.

![Adding a credential: the ways an API signs in, an AI model, databases, and more further down](docs/images/readme/credentials.png)

### 10. Work things out with formulas

A field is text, with formulas between `{{` and `}}`: `Order {{ value.id }}`,
`{{ If(value.total > 500, "big", "small") }}`. Conditions, lists and computed values take a formula in braces too.
The step's window shows what it can read, the formulas, and the output side by side. Given an order of two totes and a mug,
`{{ Round(Sum(value.lines, qty * price), 2) }}` gave `51`.

![A Set fields step: the input, seven formulas, and their output](docs/images/tour/expressions.png)

### 11. Repeat steps, and reuse workflows

A **Loop** runs its steps once for each item of a list. **Run a workflow** calls another workflow and uses what it
gives back. Here each line of an order is checked by a small stock workflow; one item was short, so the order took
the back-order branch.

![A loop that calls another workflow for each order line, then a branch](docs/images/tour/loop-canvas.png)

### 12. Decide what happens when a step fails

Try it again, carry on, catch the error in a branch, stop with a reason of your own, or start another workflow
when a run fails. A record whose run failed is kept in CatchErr with the reason, and runs again with one click.

![CatchErr: the failed orders, each with its reason, and a button to run them all again](docs/images/tour/catcherr.png)

**[The longer tour](docs/tour.md)** has every one of these with its input, its output and more pictures - and a
plain list of what is not there yet.

## How fast and how small

Measured, not estimated. Each row says how it was taken so it can be repeated.

**On a laptop, 30 November 2026** (Apple M2 Pro, 10 cores, 16 GB; a release build of this repository; every write
synced to disk before it is acknowledged; three runs, the range shown; the first two rows measured again on
6 December 2026, on this release's program):

| What | Result |
|---|---|
| `openduct start` until the studio answers | 240 to 255 ms |
| Memory when idle, broker and studio together | 21 MiB |
| One workflow run, from webhook to answer, one caller at a time | 10 ms typical, 11 ms for 95 in 100, 13 ms for 99 in 100 |
| The same with 16 callers at once | 640 to 740 runs a second; 31 to 36 ms for 95 in 100 |
| Failed or lost requests in 9,600 | 0 |
| Memory after that load | 47 MiB |

The workflow was a webhook, a step that works out an order's total, and an answer. Each of the 9,600 requests was
a full run, kept in the history.

**With a real AI model in the workflow**, almost all the time is the model's, not OpenDuct's:

| What | Result |
|---|---|
| Sort a message (mood, then category: two model calls) | 3.5 s, of which the model took 3.5 s |
| A chat answer from the agent, with a tool lookup (17 runs) | 6.9 s typical, 8.5 s for 95 in 100 |

**Published earlier**, with how each was measured, in [test results](docs/regression.md#measured):

| What | Result |
|---|---|
| The broker alone, listening after launch | about 12 ms |
| The broker alone, idle | 10.5 MiB (13 MiB with pipelines and connectors) |
| 1,000 workflows loaded and idle on one node | 113 MiB, 8% of one core |
| A burst of runs on that node | about 8,000 runs a second |
| 6,000 resting partitions on one node | 0.5% of one core |

These are one machine's numbers. OpenDuct has not yet been measured side by side with other tools at large scale,
and this page does not say that it has.

## Start it

Download a [release](#download) or [build from source](#build-from-source), then:

```sh
openduct start
# OpenDuct <version>: workspace /home/you/OpenDuct/workspace (the default for a person on Linux: no rights to
#   the machine's own place)
# OpenDuct is running.
#   Studio:  http://127.0.0.1:5480
```

Everything it keeps is in that one folder, its workspace - the workflows, pipelines and files among it as plain
files - and `openduct status` says what is where. Choose another with `--workspace`; `openduct backup` writes it
all to one file, and `openduct restore` puts it back on another machine:
[where OpenDuct keeps your work](docs/workspace.md), [backup and restore](docs/backup.md).

The first visit makes the owner's account. (A studio that other machines can reach - in a container, or with
`--studio-listen 0.0.0.0:5480` - also asks for the setup token OpenDuct writes to its output at its start:
[the first account](docs/security.md#the-first-account).) Add a credential for a model, pick a template, press **Preview**, and
switch it from **Draft** to **Live**. [Your first workflow](docs/tutorials/first-workflow.md) goes through it step by step.

## Run it on your own server

[![Deploy on Hostinger](https://assets.hostinger.com/vps/deploy.svg)](https://www.hostinger.com/docker-hosting?compose_url=https://raw.githubusercontent.com/openductile/openduct/refs/heads/main/docker-compose.yml)

The button takes you to Hostinger to buy a virtual server, paid to Hostinger, with OpenDuct on it: started from
[`docker-compose.yml`](docker-compose.yml) and the latest release. On any other server with Docker, the same file
does the same: `docker compose up -d`.

The studio answers on the server itself only. Reach it through an SSH tunnel from your own computer, and make the
owner's account at once, with the setup token OpenDuct writes at its start (`docker compose logs openduct`, the line
that begins `Setup token:`):

```sh
ssh -L 5480:127.0.0.1:5480 root@203.0.113.7    # your server's address
# then open http://localhost:5480
```

Before people or webhooks reach it from the internet, put it behind HTTPS - a proxy in front of it, or the studio's
own (`--studio-tls-cert`, `--studio-tls-key`: [the studio over HTTPS](docs/security.md#the-studio-over-https)) -
and give it its name: [`docker-compose.yml`](docker-compose.yml) has the two settings, and
[deployment](docs/deployment.md) the rest. On a computer at home, a tunnel gives webhooks, forms and chats an address
on the internet while the studio stays private: [running OpenDuct at home](docs/tunnels.md).

## Read more

- [www.ductileai.com](https://www.ductileai.com): the website of Ductile AI, which makes OpenDuct
- [How it is built](docs/architecture.md): its parts, and what happens when something fails, in two diagrams
- [The longer tour, in pictures](docs/tour.md)
- [Why OpenDuct was built](docs/story.md)
- [Formulas](docs/formula-guide.md): what a field holds, with every function
- [Expressions](docs/expressions.md), with every function
- [User guide](docs/guide/README.md) and [tutorials](docs/tutorials/README.md)
- [The studio and workflows](docs/studio.md), [AI steps](docs/ai-steps.md), [apps](docs/apps.md)
- [Adding your own apps and your own functions](docs/extending.md)
- [The apps](apps) and [the templates](templates)
- [What OpenDuct does, and does not do yet](docs/capabilities.md)
- [OpenDuct beside other kinds of tools](docs/comparison.md)
- [Deployment](docs/deployment.md) and [security](docs/security.md)
- [Where OpenDuct keeps your work](docs/workspace.md), [backup and restore](docs/backup.md), and
  [running it at home, reached from the internet](docs/tunnels.md)
- [The schema registry](docs/registry.md), [pipelines](docs/pipelines.md) and [connectors](docs/connectors.md)
- [What the broker is for](docs/use-cases.md), and [test results](docs/regression.md)

## The broker underneath

Everything above runs on an event broker that is part of the same program. It is useful on its own, too.

- **Your Kafka clients work.** OpenDuct speaks the Kafka wire protocol, so clients written for Kafka connect
  unchanged ([compatibility](#compatibility)).
- **One small binary.** Nothing else to install: no ZooKeeper, no separate controllers, no runtime. The released
  program, with the studio and every app in it, is about 71 MB ([sizes](#download)). Built from source with pipelines
  and connectors only it is about 30 MB, and 14 MB as a broker alone for small devices. On a laptop (arm64) the broker
  is listening about 12 ms after launch and idles in 13 MiB of memory (10.5 MiB as a broker alone).
- **Durable by default.** Every write is on disk (`fsync`) before it is acknowledged. Every read is
  checksum-verified. After a crash, recovery cuts off only a write that never finished and was never acknowledged.
  If acknowledged data is damaged, OpenDuct refuses to start rather than serve a log with a hole in it
  ([storage](docs/storage.md)).
- **Bounded under load and under attack.** Every limit is enforced: request size, total request memory,
  connections, fetch size and every wait. A misbehaving or malicious client loses its own connection; it cannot
  exhaust the broker.
- **Memory-safe.** Rust, with `unsafe` forbidden in every OpenDuct crate. The broker alone has no C in it at
  all; pipelines and connectors use ring for TLS and signing, whose cryptography is partly C and assembly, so
  building them needs a C compiler as well ([small devices](docs/guide/running.md#small-devices-and-edge-gateways)).
- **Pipelines with expressions.** Clean up, reshape, filter and split messages as they flow from topic to topic,
  with one short file and expressions in CEL, an open standard ([pipelines](docs/pipelines.md),
  [expressions](docs/expressions.md)).
- **Connectors.** Pipelines read from HTTP APIs, webhooks, MQTT (3.1.1 and 5), Modbus (TCP and RTU), OPC UA,
  BACnet/IP, serial lines, CAN buses, ROS 2 topics, devices on Device Connect, other Kafka clusters, PostgreSQL,
  MySQL and MongoDB (every change, as it happens), Salesforce, ServiceNow and Snowflake, and write to Elasticsearch,
  S3-compatible storage, MQTT, BACnet/IP, serial lines, CAN buses, ROS 2 topics, devices on Device Connect, other
  Kafka clusters, Salesforce, ServiceNow and Snowflake, with more coming ([connectors](docs/connectors.md)). What
  reaches a device is held to its `limits:`.
- **Embeddable.** The broker is a library too. An edge gateway or vehicle computer can carry its own durable
  event log, with nothing else to install.

## Status

OpenDuct is new, and it does not yet do everything Kafka does. It runs as one broker or as a cluster, with
transactions, log compaction, consumer groups, replication, tiered storage, a schema registry, TLS and access
rules, metrics, pipelines, connectors and the studio, which people sign in to with their organisation's identity
provider (OpenID Connect, Entra ID, SAML, LDAP) or through a proxy in front of it.
[What OpenDuct does, and does not do yet](docs/capabilities.md) has the full list, and
[the protocol page](docs/protocol.md) exactly what each Kafka API does.

## Download and build

### Download

Each [release](https://github.com/openductile/openduct/releases) has the program for Linux (x86-64 and ARM64, glibc
2.28 or newer) and for macOS on Apple silicon, with the studio's page built in.

**Sizes** (macOS on Apple silicon, measured on 2026-12-06): the download is about 44 MB. Unpacked, `openduct` is
71 MB - the broker, pipelines, connectors, the studio and every app - and `openduct-python`, which runs the built-in
Python steps, is 34 MB beside it. The container image also carries Python and Node.js for code steps (about 180 MB
more); the `-slim` image leaves them out. A build from source without the studio is about 30 MB, and a broker alone
14 MB ([small devices](docs/guide/running.md#small-devices-and-edge-gateways)).

```sh
V=v0.3.0
T=x86_64-unknown-linux-gnu    # or aarch64-unknown-linux-gnu, aarch64-apple-darwin
curl -fsSLO https://github.com/openductile/openduct/releases/download/$V/openduct-$V-$T.tar.gz
curl -fsSLO https://github.com/openductile/openduct/releases/download/$V/openduct-$V-$T.tar.gz.sha256
shasum -a 256 -c openduct-$V-$T.tar.gz.sha256    # or: sha256sum -c
tar xzf openduct-$V-$T.tar.gz
./openduct-$V-$T/openduct serve --memory
```

On macOS, a browser marks what it downloads as coming from the internet, and macOS refuses to open `openduct` and
`openduct-python` while they carry that mark, as they are not notarized by Apple. Once the checksum matches, clear the
mark in the unpacked folder: `xattr -d com.apple.quarantine openduct openduct-python`. A download made with `curl`,
as above, carries no mark.

Every release is built by this repository's CI and carries signed provenance and bills of materials:
[checking a release](docs/security.md#checking-a-release) shows how to verify one.

### Build from source

Build with [Rust](https://rustup.rs) and [Node.js](https://nodejs.org) 22 (for the studio's page).
`rustup` installs the pinned toolchain from `rust-toolchain.toml` by itself.

```sh
git clone https://github.com/openductile/openduct
cd openduct
(cd ui && npm ci && npm run build)    # the studio's page, built into the program
cargo build --release
./target/release/openduct start --data-dir ./data    # the broker and the studio
```

Then [getting started](docs/guide/getting-started.md) creates a topic and sends to it, and
[connecting](docs/guide/connecting.md) shows a Kafka client in a program of your own.

## JavaScript and Python steps

A workflow step can be a few lines of JavaScript or Python, for what formulas and expressions do not reach: scoring
rules, a loop over a list, reshaping a payload. Both languages are built in, with nothing to install, and each
script runs in a sandbox with no files and no network.
[Adding your own functions](docs/extending.md#a-code-step) has an example, the limits and what the sandbox allows.

A step can instead run on the machine's own Python or Node.js (`runtime: python`, `runtime: node`) with any package
from PyPI or npm, each at an exact version: installed and locked when the workflow is saved, run in a process of its
own with a clean environment and, on Linux, no access to OpenDuct's data or keys. On macOS and Windows, where a step
cannot be kept from OpenDuct's own files, such steps do not run unless the admin starts OpenDuct with
`--allow-unconfined-code-steps`. The container image carries Python and Node.js for
them; the `-slim` image leaves them out. [Code steps](docs/studio/code-steps.md) has the details.

## Running it for real

```sh
openduct serve \
  --listen 0.0.0.0:9092 \
  --advertise broker-1.internal:9092 \
  --workspace /opt/openduct/workspace \
  --tls-cert broker.pem --tls-key broker.key \
  --credentials-file users.json --acl-file rules.json
```

`--advertise` is the address clients are told to reconnect to, so it must be one they can reach. OpenDuct refuses
to listen on `0.0.0.0` without it rather than hand clients an address that cannot work - and without TLS, sign-in
and access rules, rather than serve a network it cannot trust: see [security](docs/security.md).

Every option can also be set through an environment variable (`OPENDUCT_LISTEN`, `OPENDUCT_WORKSPACE`, ...),
except secrets: a password, the cluster secret or a storage key comes from a file, never from the environment
([secrets are files](docs/deployment.md#secrets-are-files)). `openduct serve --help` lists them all. [docs/deployment.md](docs/deployment.md) covers systemd, Kubernetes
probes, small devices and sizing.

| Command | What it does |
|---|---|
| `openduct start` | Run the broker and the studio, where workflows are built in the browser. |
| `openduct serve` | Run the broker alone until Ctrl-C or SIGTERM, then stop cleanly. |
| `openduct status` | Where the installation keeps its work, each folder's size, whether it runs, changes to its files not taken in, and the last backup. |
| `openduct backup [--to <place>] [--keep N]` | The whole installation in one checked file, while it runs: to a folder, a file, `s3://` or `sftp://` (also `--list`, `--check`); see [backup and restore](docs/backup.md). |
| `openduct restore <backup> --key-file <file>` | Put a backup back into an empty workspace, every file and the key checked first. |
| `openduct topic create <name> [--partitions N] [--retention-ms MS]` | Create a topic. |
| `openduct topic list` | List topics and their partition counts. |
| `openduct topic delete <name>` | Delete a topic and its data. |
| `openduct send <topic> [message...]` | Send messages, or one per line of standard input. |
| `openduct read <topic> [--follow]` | Print the messages a topic holds, and optionally wait for more. |
| `openduct pipeline run <file>` | Run a pipeline (also `check` and `test`). |
| `openduct workflow check <file>` | Check a workflow file (also `test`, on sample events, sending nothing; `test --cases`, on its kept cases). |
| `openduct workflow compare`, `replay`, `compare-models` | Two versions on the same kept cases; a kept run put through a version again; the kept cases run for each of several models. |
| `openduct workflow pull`, `diff`, `push`, `rollback`, `promote` | Workflows between a folder and a running studio, and from one environment to the next ([CI/CD](docs/cicd.md)). |
| `openduct init [folder]` | A folder to write workflows in as files: an example, the schema of a workflow file for the editor, and `AGENTS.md` for an AI coding assistant ([workflows as files](docs/coding-assistants.md)). |
| `openduct reference [topic]` | What a workflow file may say: its settings, formulas, triggers, kinds of step and apps, with real examples (also `openduct app show <app>`, and `openduct schema workflow` for the JSON Schema). |
| `openduct mcp` | An MCP server for an AI coding assistant writing workflow files: it pushes drafts only ([building MCP server](docs/building-mcp.md)). |
| `openduct workflow to-formulas <files>` | Convert files made before formulas, so that what is between `{{` and `}}` is a formula (`--write` changes them). |
| `openduct app new <id>` | Start an app (also `check`, `test`, `try`, `list`, `show`, and `from-openapi` and `from-mcp` to make one from a vendor's API description or MCP server): see [apps](docs/apps.md). |
| `openduct packages install <files>` | Install the packages the code steps of workflow files name, ahead of their runs (also `list` and `forget`). |
| `openduct cluster status` | A cluster's brokers, what each holds and leads, and the moves under way (also `rebalance` and `remove-broker <id>`). |
| `openduct user add --file <file> --name <name>` | Let a name sign in with SCRAM: written to the credentials file, its password read from standard input (also `user remove`). |
| `openduct health` | Exit 0 if the broker answers, 1 if not; `--ready`, if it can be relied on (in a cluster: joined, and level with its leaders). |

## Examples

| Example | What it shows |
|---|---|
| [`examples/sensor-telemetry`](examples/sensor-telemetry) | Simulated sensors producing readings, keyed so each sensor stays in order, and a consumer following every partition (Rust, with an ordinary Kafka client). |
| [`examples/embedded-broker`](examples/embedded-broker) | OpenDuct inside your own program: an edge gateway with its own durable log that survives restarts. |
| [`examples/pipelines`](examples/pipelines) | Sixteen pipelines, from cleaning orders to reading machines over MQTT, Modbus and OPC UA and capturing changes from PostgreSQL, MySQL and MongoDB. Each with sample input and its exact output. |

## As a library

```rust
use std::sync::Arc;
use openduct_broker::{Broker, BrokerConfig};
use openduct_storage::{FileStore, FileStoreConfig};

let store = FileStore::open("edge-log", FileStoreConfig::default())?;
let broker = Broker::start(BrokerConfig::new("127.0.0.1:9092".parse()?), Arc::new(store)).await?;
// ... any Kafka client on the machine can now use 127.0.0.1:9092 ...
broker.shutdown().await;
```

[Architecture](docs/architecture.md) names each crate and how they fit together.

## Compatibility

OpenDuct implements the Kafka APIs a producer, a consumer, a consumer group and a transaction need, and those that
change a topic's settings, at the versions current clients use; [docs/protocol.md](docs/protocol.md) lists each one.
The end-to-end tests run over TCP with an independent Kafka client,
[rskafka](https://crates.io/crates/rskafka), in the full test run made before each release
([what runs, and when](docs/regression.md#what-runs-and-when)). Each run creates, lists and deletes topics, produces and fetches, runs
long polls, checks consumer groups and their commits and idempotent producers, and sends hostile input.
Transactions and the schema registry are also run against other people's clients: Apache Kafka's own command-line
tools, librdkafka's transactional producer (through `confluent-kafka`), and Confluent's serializers
([how](crates/openduct-broker/tests/clients/README.md), [schema registry](docs/registry.md)). If a client does not work with OpenDuct, please
[open an issue](https://github.com/openductile/openduct/issues).

## Testing

Every pull request runs format and lint, the unit tests of the crates it can reach - the log's recovery among
them - on Linux and macOS, builds for other targets, the container image and half a minute of fuzzing a target. The
integration tests - end to end over TCP with an independent Kafka client, the cluster drills, hostile input
everywhere OpenDuct reads bytes it did not write, every template on its own sample - run in the full test, started
by hand on `main` before each release. [Test results](docs/regression.md) says what runs when, what each suite
covers, and the measurements;
[CONTRIBUTING.md](CONTRIBUTING.md) says how to run them.

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. Every contributor agrees to the
[Contributor License Agreement](CLA.md) on their first pull request, and maintainers merge through pull requests
with every check passed ([governance](GOVERNANCE.md) says how changes arrive today). Please follow the [Code of Conduct](CODE_OF_CONDUCT.md).

Report security problems privately, as [SECURITY.md](SECURITY.md) describes, never in a public issue.

## License

Copyright 2026 Ductile AI, Inc. Licensed under the [Apache License, Version 2.0](LICENSE); see [NOTICE](NOTICE).

Apache Kafka and Kafka are trademarks of the Apache Software Foundation. OpenDuct is an independent implementation
of the Kafka wire protocol, and is not affiliated with or endorsed by the Apache Software Foundation.
