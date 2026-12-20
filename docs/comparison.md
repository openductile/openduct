# OpenDuct beside other kinds of tools

OpenDuct is three things in one program you run yourself: an **event broker** that speaks the Kafka protocol,
**pipelines** that clean up and move messages, and a **studio** where workflows are built on top of both. Most tools
do one of these. This page sets OpenDuct beside each kind of tool, says where that kind is stronger, and when to
choose which. What OpenDuct lacks is listed in full in [capabilities.md](capabilities.md#what-it-does-not-do-yet).

What is said here of other tools is of a kind as a whole; each product differs. Check a product's current terms and
prices before deciding.

## At a glance

| Kind of tool | What it is | Where it runs |
|---|---|---|
| **OpenDuct** | Kafka-protocol broker, pipelines and a workflow studio, one binary, Apache 2.0 | Your machines: a server, a cluster, an edge device, or inside your program |
| **Hosted automation services** | Workflows across thousands of SaaS apps, drawn in a browser | The maker's cloud only |
| **Self-hosted automation tools** | Workflows across hundreds of apps, run on your machines or in the maker's cloud | Your machines or the maker's cloud |
| **Enterprise integration platforms** | Integration, automation and API management across a company's systems | The maker's cloud, with agents or runtimes on your machines |
| **Kafka-protocol brokers** | Event streaming platforms that Kafka clients talk to | Your machines, or hosted offerings |
| **Agent libraries** | Code libraries for building AI agents | Inside your program |
| **Durable execution engines** | Workflows written as code that survive crashes | Your machines or the maker's cloud |

## Workflow and integration platforms

| | OpenDuct | Hosted automation services | Self-hosted automation tools | Enterprise integration platforms |
|---|---|---|---|---|
| Run it yourself | Yes | No | Yes | Partly: agents or runtimes |
| Price basis | Free and open | Per task or operation | Per execution in their cloud; often free self-hosted for internal use | Contract |
| Apps | Apps for popular services, and a kit to build more from a definition file; steps of its own for databases, files, devices and MCP servers on your own network | Thousands | Hundreds, plus community additions | Hundreds to over a thousand, enterprise systems among them |
| A durable log under each workflow | Yes: each event kept on a topic until handled | No | Only with a queue, in some setups | Internal |
| Order per key, many runs at once | Yes, for events with a key (a topic's; a webhook's have none yet) | No, or in order one at a time | No | Depends on the flow |
| Failed runs kept to run again | CatchErr | Often, on paid plans | Error workflows and retries | Yes |
| Code steps | Yes | Yes | Yes | Yes |
| AI step, any model | Yes, models on your machine too | Yes | Yes | Yes |
| AI agents with tools and memory | Yes: tools are steps, other workflows and other agents; memory on the broker | Yes | Yes | Yes |
| MCP | Yes: workflows as tools for AI assistants, any server's tools in a step | Yes | Yes | Yes |
| Approvals and forms mid-run | Yes: forms, approvals, waits for a call or a time, kept on the log | Yes | Yes | Yes, or partly |
| Audit log | Yes: every change, who made it and how it was answered | Paid plans | Enterprise plans | Yes |
| Single sign-on | Yes: OpenID Connect, Entra ID, SAML, LDAP, or a proxy in front | Paid plans | Enterprise plans | Yes |
| Speaks Kafka to your systems | It is the broker | Through an app | Through an app | Through a connector |

**Where they are stronger.** Hosted automation services cover thousands of apps, with triggers for each, and there
is nothing to run; the best of them map data from one shape to another by drawing. Self-hosted automation tools have
deep AI tooling - agents, tools, memory, MCP - and large communities. Enterprise integration platforms bring
governance: environments and promotion, audit, API management, and connectors for SAP, mainframes
and EDI.

**Where OpenDuct differs.** Every event a workflow handles is first kept on a durable, replicated log. That gives
what a chain of HTTP calls does not: a crash repeats a run rather than losing it, events with the same key stay in
order while others run at once, failed events wait in CatchErr to run again, and other programs can read the same
events with any Kafka client. It runs anywhere one binary runs, keeps data on your own machines, and has no per-task
price. It is new, and has far fewer apps than the hosted services.

**Choose OpenDuct** when events must not be lost or reordered, when data has to stay on your machines, when the same
events feed workflows and your own programs, or when per-task prices grow with volume. **Choose a hosted service**
for the widest set of SaaS apps with nothing to run. **Choose an enterprise integration platform** for
company-wide integration with API management and governance.

## Brokers

| | OpenDuct | Other Kafka-protocol brokers |
|---|---|---|
| Protocol | Kafka | Kafka |
| What to install | One binary | From one binary to brokers, controllers and platform components |
| Smallest footprint | 10.5-13 MiB idle; 14 MB binary | From about a gigabyte to several gigabytes of memory per broker |
| Replication | Raft per partition | Raft per partition, or in-sync replicas with controllers |
| Tiered storage (S3) | Yes | Yes, in some under an enterprise licence |
| Transactions, exactly-once | Yes | Yes |
| Log compaction | Yes | Yes |
| Schema registry | Built in | Built in, or separate |
| Connectors | Its own pipelines' | Kafka Connect, or their own |
| Stream processing | Per message (CEL) | From per message to stream processing with state |
| Workflows and apps | Built in | No |
| As a library in your program | Yes (Rust) | No |
| Memory safety | Rust, `unsafe` forbidden | A managed runtime, or C++ |
| Licence | Apache 2.0 throughout | From Apache 2.0 to source-available and proprietary, often differing by part |

**Where they are stronger.** The established brokers are the most complete: Kafka Connect, stream processing with
state, managed clouds, and years of use at the largest scale; the fastest serve the Kafka protocol at very high
throughput per machine. Messaging servers with a protocol of their own are lighter still, when the Kafka protocol is
not needed. OpenDuct has not yet been measured against any of them for throughput or latency at scale; what is
measured is in [test results](regression.md#measured).

**Where OpenDuct differs.** It is a Kafka-protocol broker small enough for a gateway, a robot or a single small VM,
and embeddable as a Rust library, with no `unsafe` code and every resource bounded against hostile clients. It is
licensed Apache 2.0 throughout - replication and tiered storage included - and carries pipelines, connectors and a
workflow studio in the same binary.

**Choose OpenDuct** for Kafka clients at the edge or on small machines, for a broker inside your own program, for
development and CI without a heavy cluster, or for events and the workflows that act on them in one place. **Choose
an established broker** when you need Kafka Connect, stream processing with state, or the largest scale.

## Agent libraries

Agent libraries are code: you write an agent - a graph of steps where a model chooses tools, keeps memory, waits for
a person, and its state is checkpointed - and run it in your own program. OpenDuct is not a library for agents: its
AI step asks a model one question inside a workflow, the same form whatever the model, and its agent step lets a
model choose among the workflow's own steps - HTTP requests, scripts, other workflows, apps' actions, other agents -
over several turns, with memory, with the event, the retries and the history around it. It has no graph of its own
to program and no checkpoints of a conversation in the middle.

They fit together. An agent built with a library can read and write OpenDuct topics with any Kafka client, or be
called from a workflow's HTTP step; OpenDuct gives it durable events in and out, ordering, retries and a record of
every run. **Choose a library** for agents that loop, plan and use tools in code. **Choose OpenDuct** for the events
around them, and for AI steps that run on every order, ticket or message without code.

## Durable execution engines

A durable execution engine runs workflows written as code and keeps their state through crashes, for runs that last
minutes or months, with signals and timers. OpenDuct's workflows are built in the studio and run on events from a
durable log. A run can wait for a form, an approval, a call or a time - up to 90 days, kept on the log - but nothing
else reaches into a running workflow, and there are no workflows as code. **Choose an engine** for long-lived
processes written by developers. **Choose OpenDuct** for event-driven workflows that people build and watch in a
browser.
