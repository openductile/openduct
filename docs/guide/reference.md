# Command reference

```text
openduct start                  run the broker and the studio (workflows in the browser)
openduct serve                  run the broker alone until Ctrl-C or SIGTERM
openduct topic create <name>    create a topic
openduct topic list             list topics and their partition counts
openduct topic delete <name>    delete a topic and everything in it
openduct send <topic> [msg...]  send messages, or one per line of standard input
openduct read <topic>           print the messages a topic holds
openduct pipeline check <file>  check a pipeline file and every expression in it
openduct pipeline test <file> --input <messages>   try a pipeline on sample messages, with no broker
openduct pipeline run <file>    run a pipeline until Ctrl-C or SIGTERM
openduct workflow check <file>  check a workflow file: its trigger, every step, every expression
openduct workflow test <file> --input <events>   run a workflow on sample events, sending nothing
openduct workflow test <file> --cases            run a workflow on its kept cases
openduct workflow compare|replay|compare-models  versions, kept runs and models tried on kept cases
openduct workflow pull|diff|push|rollback|promote   workflows between a folder and a running studio (see cicd.md)
openduct init [folder]          a folder to write workflows in as files, with AGENTS.md for an AI coding assistant
openduct reference [topic]      what a workflow file may say: settings, formulas, triggers, steps and apps
openduct schema workflow        the JSON Schema of a workflow file, for an editor
openduct mcp                    an MCP server for an AI coding assistant writing workflow files (drafts only)
openduct app new|check|test|try|list|show       build an app (see apps.md); show: its actions and inputs
openduct app from-openapi|from-mcp              make an app from an API description or an MCP server
openduct packages install|list|forget           the packages code steps name, installed ahead of their runs
openduct cluster status|rebalance|remove-broker  a cluster's brokers and partitions
openduct user add|remove --file <file> --name <name>   a name that may sign in with SCRAM (password from standard input)
openduct health                 exit 0 if a broker answers, 1 if not (--ready: if it can be relied on)
openduct --version              the version
openduct <command> --help       the help for one command
```

Every command exits with status 0 when it succeeds and 1 when it does not, printing the reason on standard error.

A command whose reader goes away before it has written everything (`openduct workflow check orders.yaml | head -1`)
stops quietly with status 141, the status a shell gives a program a closed pipe stopped: it had not reached its
own verdict. `openduct read`, which only prints what a topic holds, ends with status 0.

## openduct start

Runs the broker - with every `serve` setting below - and, beside it, the studio ([studio](../studio.md)). Its own
settings:

| Setting | What it does |
|---|---|
| `--studio-listen <addr>` | Where the studio listens: `127.0.0.1:5480` by default, this machine only. `0.0.0.0:5480` accepts others: put it behind HTTPS, and name it with `--studio-host`. |
| `--studio-setup-token-file <file>` | A file holding the setup token (one line, 16 characters or more): the studio's first account is made only with it. Without this, a studio that listens beyond `127.0.0.1` makes a token at its start and writes it to its output (`Setup token:`); one on `127.0.0.1` asks for none ([the first account](../security.md#the-first-account)). Also `OPENDUCT_STUDIO_SETUP_TOKEN_FILE`. |
| `--studio-host <name>` | A name the studio is reached by (`flows.example.com`), beside localhost and its address. A request naming any other is refused. |
| `--studio-secure-cookies` | Mark session cookies Secure: the studio is reached over HTTPS, through a proxy that ends TLS. |
| `--studio-tls-cert <file>`, `--studio-tls-key <file>` | The studio serves HTTPS itself, and only HTTPS: TLS 1.3, with this certificate (PEM, the chain after it) and its key. Both or neither; read at start ([security](../security.md#the-studio-over-https)). |
| `--studio-url <url>` | The address people reach the studio by (`https://flows.example.com`): what the one-time addresses of waiting runs start with, and where vendors send people back after an app sign-in (`<url>/oauth/callback`). Without it, app sign-ins work only on this machine (`localhost`). |
| `--installation-id <name>` | The name app sign-ins' states give this installation (small letters, digits, `-`; at most 63): what tells installations apart when they share one callback address. Default: sixteen hex digits from the installation's key. |
| `--allow-private-network` | Let workflows and the studio's pipelines reach this machine's own network (localhost, private ranges, link-local) - a model server or a database beside OpenDuct. Off by default. |
| `--model-calls-unmasked` | Send workflows' models the text as it is. By default the values with a recognisable shape in a request to a model - e-mail addresses, phone numbers, cards, IBANs, IP addresses, national id numbers, keys, tokens, passwords in links - are replaced by numbered placeholders before it leaves and put back in the answer; names, postal addresses, free text and files' contents are not ([AI steps](../ai-steps.md#what-is-masked-before-a-model-is-asked)). For models of your own, on your own machines. Also `OPENDUCT_MODEL_CALLS_UNMASKED=true`. |
| `--apps-dir <dir>` | A folder of apps of your own (`<dir>/<id>/app.yaml`), beside those OpenDuct comes with ([apps](../apps.md)). |
| `--setup-admin <email>`, `--admin-token-file <file>` | Set the studio up as it starts: its admin and a first workspace, and a token that acts as the admin on the API. The first visit then makes no account ([unattended setup](../studio/unattended-setup.md)). |
| `--no-password-sign-in` | Take no passwords: people come in from the site the studio is part of, through an identity provider, or with a token. |
| `--sign-in-file <file>` | The identity providers people sign in with - OpenID Connect, Entra ID, SAML, LDAP, a proxy in front of the studio - and the roles their groups give ([signing in with an identity provider](../studio/sign-in.md)). Read at start; its secrets are files it names. Also `OPENDUCT_SIGN_IN_FILE`. |
| `--studio-key-file <file>` | The key credentials are sealed with, from a file kept outside the data directory. A wrong or missing key stops the start. |
| `--script-memory-mib <n>`, `--scripts-at-once <n>` | The memory each script may take (1024 MiB unless set), and how many run at once (the rest wait their turn). |
| `--fastest-schedule-secs <n>` | The shortest time a schedule may leave between two runs: a workflow asking for less is refused when saved. |

## openduct workflow, app, cluster, user

| Command | What it does |
|---|---|
| `workflow check <file>` | Read a workflow file (YAML or JSON) and say what is wrong, and where, without running it. Then what to look at before it goes live: no `retry` or `on_error` on any step that reaches outside, a webhook with no `token`, a key written into a step, more than 30 steps, four steps in a row that only shape data, an HTTP step that takes any certificate. `--strict` fails on any of these. |
| `workflow test <file> --input <events>` | Run it on sample events, one JSON value per line, sending nothing: each run, step by step. `--workflows-dir <dir>`: a folder of workflow files in which its `run_workflow` steps find the workflows they run, by a workflow's name or its file's name without the ending; they run as test runs too. |
| `app new <id>` | Start an app: a folder with its definition, a README and a recorded test, ready to change. |
| `app check [dirs]` / `app test [dirs]` | Check apps' definitions / run their recorded exchanges, with no account and no network. |
| `app try <app> <action> --credential-file <file> [--send]` | Show the request one action makes, or send it as a workflow step would ([apps](../apps.md)). |
| `app list` | The apps this build carries. |
| `app from-openapi <description>` / `app from-mcp <server>` | Make an app from a vendor's API description, or from the tools of its MCP server ([apps](../apps.md)). |
| `workflow test <file> --cases` | Run it on its kept cases: which passed, what differed ([kept cases](../studio/cases.md)). |
| `workflow compare`, `workflow replay`, `workflow compare-models` | Two versions on the same kept cases; a kept run put through this version again, nothing sent; the kept cases run for each of several models ([kept cases](../studio/cases.md)). |
| `workflow pull`, `diff`, `push`, `rollback`, `promote` | Workflows between a folder and a running studio, and from one environment to the next ([CI/CD](../cicd.md)). `push --draft` saves drafts only: switched off, a live workflow refused. |
| `workflow sheet <file> [--out <file>]` | Its handover sheet: one page in plain words, made from the file by rules alone - printed as Markdown, or written as Markdown or a PDF ([handover sheet](../studio/handover-sheet.md)). |
| `workflow shape <workflow> [--accept <step>]` | What a running studio keeps of the shape of a workflow's answers - the fields it reads from each step's answer, and their kinds - or a step's new answer accepted ([runs](../studio/runs.md#when-an-answer-changes-shape)). |
| `init [folder]` | A folder to write workflows in as files: `AGENTS.md`, `workflow.schema.json` and an example in `workflows/`; nothing there is overwritten ([workflows as files](../coding-assistants.md)). |
| `reference [topic] [--json]` | What a workflow file may say: its settings, formulas, triggers and kinds of step; `steps`, `triggers`, `apps`, one kind (`for_each`) or one app, with real examples from the templates. |
| `app show <app> [--json]` | An app from its definition: actions, their inputs and what they give, its credentials, its triggers, a step to start from. |
| `schema workflow [--out <file>]` | The JSON Schema (draft-07) of a workflow file, made from what the workflow reader takes and the apps' definitions. |
| `mcp [--root <dir>] [--studio <url>]` | An MCP server on standard input and output for an AI coding assistant: the reference, the schema, a file checked and tested, workflows pushed as drafts ([building MCP server](../building-mcp.md)). |
| `packages install <files>`, `packages list`, `packages forget <id>` | The packages the code steps of workflow files name: installed ahead of their runs, listed, or forgotten to be resolved again ([code steps](../studio/code-steps.md)). |
| `cluster status` | The brokers, how many partitions each holds and leads, and the moves under way. |
| `cluster rebalance` | Spread the partitions evenly over the brokers, moving as few as possible. |
| `cluster remove-broker <id>` | Take a broker out: its partitions move to the others first. |
| `user add --file <file> --name <name>` / `user remove --file <file> --name <name>` | A name that may sign in with SCRAM, in the credentials file (`--file`, or `OPENDUCT_CREDENTIALS_FILE`); the password is read from standard input, never from an argument. |

### More settings of `openduct start`

These are documented with what they do:

| Settings | Where |
|---|---|
| `--files-root`, `--allow-commands`, `--command`, `--script-shell`, `--ssh-trust-first-use`, `--agent-commands-unapproved` | [commands](../studio/commands.md), [storage](../studio/storage.md) |
| `--browser`, `--desktop` | [browser](../studio/browser.md), [computer use](../studio/computer-use.md) |
| `--keep-runs`, `--keep-values`, `--trim-every-secs` | [runs](../studio/runs.md), [keep nothing](../studio/keep-nothing.md) |
| `--trusted-proxy`, `--webhook-sign-in-failures`, `--webhook-sign-in-window-secs`, `--webhook-cool-off-secs` | [security](../security.md), [triggers](../studio/triggers.md) |
| `--installation-token-file` | [the installation's API](../studio/installation.md) |
| `--python-interpreter`, `--node-interpreter`, `--npm`, `--python-index`, `--npm-registry`, `--allow-unconfined-code-steps` | [code steps](../studio/code-steps.md) |

## openduct serve

Each setting can be given as a flag or as an environment variable. A flag wins over the environment.

### Where it listens

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--listen` | `OPENDUCT_LISTEN` | `127.0.0.1:9092` | The address and port to listen on. `0.0.0.0:9092` accepts every interface (and then needs `--advertise`). |
| `--advertise` | `OPENDUCT_ADVERTISE` | the listen address | The `host:port` clients are told to connect to. It must be reachable by them. |
| `--node-id` | `OPENDUCT_NODE_ID` | `0` | The broker id clients see. |
| `--cluster-id` | `OPENDUCT_CLUSTER_ID` | `openduct` | The cluster id clients see. |

### Where it keeps data

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--data-dir` | `OPENDUCT_DATA_DIR` | `openduct-data` | The directory for the durable log. It is created if missing, and only one broker may use it at a time. |
| `--memory` | `OPENDUCT_MEMORY` | off | Keep everything in memory instead: fast, and gone when the broker stops. |
| `--fsync` | `OPENDUCT_FSYNC` | `always` | `always`: every message is on disk before it is confirmed. `never`: left to the operating system, which is faster, but a machine crash can lose recent messages. |
| `--segment-mib` | `OPENDUCT_SEGMENT_MIB` | `64` | The size at which a log file (segment) is closed and a new one started. Retention removes whole segments. |
| `--retention-check-secs` | `OPENDUCT_RETENTION_CHECK_SECS` | `60` | How often expired messages are removed. |

### Topics

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--auto-create-topics` | `OPENDUCT_AUTO_CREATE_TOPICS` | on | Create a topic when a Kafka client writes to it or asks for it before it exists, with `--default-partitions` partitions, as Kafka clients expect. A fetch never creates one. `false` (`--auto-create-topics false`, or the variable set to `false`) turns it off; access rules always do. |
| `--default-partitions` | `OPENDUCT_DEFAULT_PARTITIONS` | `1` | Partitions of a topic created automatically or without a count. |

### Consumer groups

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--group-initial-rebalance-delay-ms` | `OPENDUCT_GROUP_INITIAL_REBALANCE_DELAY_MS` | `3000` | How long a new group waits for more members before handing out partitions, so members starting together are not reshuffled one by one. |

### Limits

Each of these protects the broker from a client that sends too much, too slowly or too often.

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--max-request-mib` | `OPENDUCT_MAX_REQUEST_MIB` | `100` | The largest single request. A larger one closes that client's connection. |
| `--max-request-memory-mib` | `OPENDUCT_MAX_REQUEST_MEMORY_MIB` | `256` | All requests in flight together. When it is spent, reading waits. At least `--max-request-mib`. |
| `--request-read-timeout-secs` | `OPENDUCT_REQUEST_READ_TIMEOUT_SECS` | `60` | How long a request may take to arrive once it has started. |
| `--max-fetch-mib` | `OPENDUCT_MAX_FETCH_MIB` | `55` | The most data one read returns. The first batch is always sent whole. |
| `--max-connections` | `OPENDUCT_MAX_CONNECTIONS` | `10000` | Client connections at once. More wait for a free slot. |
| `--idle-timeout-secs` | `OPENDUCT_IDLE_TIMEOUT_SECS` | `600` | A connection that sends nothing, or does not read its answers, for this long is closed. |

### Logs

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--log-format` | `OPENDUCT_LOG_FORMAT` | `text` | `text` for people, `json` for log collectors. |
| | `RUST_LOG` | `info` | How much to log: `error`, `warn`, `info`, `debug` or `trace`. |
| `--log-dir` | `OPENDUCT_LOG_DIR` | the data directory's `logs` | Where the log is also kept on disk, as OpenTelemetry log records, a file a day; `none`: no files. |
| `--log-keep-days` | `OPENDUCT_LOG_KEEP_DAYS` | `14` | How many days of log files are kept. |
| `--metrics-listen` | `OPENDUCT_METRICS_LISTEN` | off | Serve `/metrics` for Prometheus, and `/ready`, at this address ([observability](../observability.md)). |
| `--metrics-token-file` | `OPENDUCT_METRICS_TOKEN_FILE` | none | The token Prometheus must send; needed beyond the loopback address. |

### Clusters and tiered storage

`--brokers`, `--replication-listen`, `--cluster-secret-file`, `--replication-factor` and the other cluster settings
are in [cluster](../cluster.md); the `--tier-s3-*` settings of tiered storage in [storage](../storage.md) and
[cluster](../cluster.md).

### Schema registry

Off unless `--registry-listen` is given. [The schema registry](../registry.md) has who may do what and how its
clients sign in.

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--registry-listen` | `OPENDUCT_REGISTRY_LISTEN` | off | Serve the registry (Confluent's REST API) at this address, such as `127.0.0.1:8081`. Its schemas are kept in the topic `_schemas`, so every broker given this serves the same registry. |
| `--registry-token-file` | `OPENDUCT_REGISTRY_TOKEN_FILE` | - | A token (16 characters or more) that may do everything in the registry. Needed to listen beyond the loopback address. |
| `--registry-tls-cert`, `--registry-tls-key` | `OPENDUCT_REGISTRY_TLS_CERT`, `OPENDUCT_REGISTRY_TLS_KEY` | the broker's | HTTPS (TLS 1.3) with a certificate of its own; without them the broker's `--tls-cert` and `--tls-key` are used when given. |
| `--registry-tls-client-ca` | `OPENDUCT_REGISTRY_TLS_CLIENT_CA` | - | The authority whose certificates identify the registry's clients. |
| `--registry-broker-tls-ca`, `--registry-broker-tls-server-name` | `OPENDUCT_REGISTRY_BROKER_TLS_CA`, `..._SERVER_NAME` | - | How the registry reaches its own broker when that broker's port speaks TLS. |
| `--registry-broker-tls-cert`, `--registry-broker-tls-key` | `OPENDUCT_REGISTRY_BROKER_TLS_CERT`, `..._KEY` | - | A certificate the registry presents to the broker as its identity. |
| `--registry-broker-sasl-mechanism` | `OPENDUCT_REGISTRY_BROKER_SASL_MECHANISM` | - | `scram-sha-512`, `scram-sha-256`, `plain` or `oauthbearer`: how the registry signs in to the broker. |
| `--registry-broker-user`, `--registry-broker-password-file`, `--registry-broker-token-file` | `OPENDUCT_REGISTRY_BROKER_...` | - | The name and password, or the token, it signs in with. |

## openduct topic create

```sh
openduct topic create <name> [--partitions N] [--retention-ms MS]
```

| Option | Default | Meaning |
|---|---|---|
| `<name>` | | 1 to 249 letters, digits, `.`, `_` and `-`. |
| `--partitions` | `1` | 1 to 10,000. |
| `--retention-ms` | keep forever | Remove messages older than this many milliseconds. |

## openduct send

```sh
openduct send <topic> [message...] [--key KEY] [--header name=value]... [--partition N]
```

Each message given on the command line is sent. Without any, each line of standard input is one message, and blank
lines are skipped. `send` prints how many messages it sent.

| Option | Default | Meaning |
|---|---|---|
| `--key` | none | The key every message carries. Messages with the same key go to the same partition, chosen as other Kafka clients choose it, so they stay in order. |
| `--header` | none | A header for every message, as `name=value`. Repeat it for more. |
| `--partition` | chosen | Send to this partition. Without it and without a key, batches take the partitions in turn. |

## openduct read

```sh
openduct read <topic> [--from earliest|latest|OFFSET] [--follow] [--max N] [--partition N] [--group NAME] [--format value|json]
```

| Option | Default | Meaning |
|---|---|---|
| `--from` | `earliest` | Where to start: `earliest` (every message kept), `latest` (only messages that arrive from now on), or an offset. |
| `--follow` | off | Keep waiting for new messages instead of stopping at the end. Ctrl-C stops it. |
| `--max` | all | Stop after this many messages. |
| `--partition` | every partition | Read only this partition. |
| `--group` | none | Remember how far the reading got under this name, and carry on from there next time. |
| `--format` | `value` | `value`: each message's value on a line. `json`: one JSON line per message with its topic, partition, offset, timestamp, key, headers and value. |

`read` reads messages that any Kafka client sent, compressed or not (gzip, snappy, lz4 and zstd).

## openduct pipeline

```sh
openduct pipeline check <file>
openduct pipeline test <file> --input <messages>
openduct pipeline run <file> [--bootstrap host:port]
```

| Command | What it does |
|---|---|
| `check` | Reads the pipeline file and compiles every expression. Any mistake is shown with its place. |
| `test` | Runs the pipeline over a file of sample messages (one value per line) with no broker, and prints one line per message it would write and one per message that would fail. |
| `run` | Runs the pipeline against a broker until Ctrl-C or SIGTERM. Copies started with the same file share the topic's partitions. Every 10 seconds, and when it stops, it prints how many messages it read, wrote and set aside. |

[Pipelines](../pipelines.md) describes the file.

## openduct topic list, topic delete, send, read, pipeline run, health

| Option | Environment | Default | Meaning |
|---|---|---|---|
| `--bootstrap` | `OPENDUCT_BOOTSTRAP` | `127.0.0.1:9092` | The broker to talk to. |
| `--timeout-secs` | | `10` | Give up after this many seconds. |

`topic create` takes the same two options. `topic delete` cannot be undone.

## Security settings

| Flag | Environment | Default | What it does |
|---|---|---|---|
| `--tls-cert`, `--tls-key` | `OPENDUCT_TLS_CERT`, `OPENDUCT_TLS_KEY` | - | TLS 1.3 on the client port. |
| `--tls-client-ca` | `OPENDUCT_TLS_CLIENT_CA` | - | The authority whose certificates identify clients. |
| `--tls-client-certs` | `OPENDUCT_TLS_CLIENT_CERTS` | `none` | `none`, `optional` or `required` (mutual TLS). |
| `--credentials-file` | `OPENDUCT_CREDENTIALS_FILE` | - | SCRAM-SHA-256/512 sign-in (`openduct user add`). |
| `--sasl-plain` | `OPENDUCT_SASL_PLAIN` | off | Also PLAIN, over TLS only. |
| `--token-issuer`, `--token-audience`, `--token-jwks-file` | `OPENDUCT_TOKEN_*` | - | OAUTHBEARER sign-in with signed tokens. |
| `--token-principal-claim` | `OPENDUCT_TOKEN_PRINCIPAL_CLAIM` | `sub` | The token's claim that names the principal. |
| `--acl-file` | `OPENDUCT_ACL_FILE` | - | The access rules (deny by default). |
| `--max-session-secs` | `OPENDUCT_MAX_SESSION_SECS` | `3600` | Sign in again after this long. |
| `--allow-anonymous` | `OPENDUCT_ALLOW_ANONYMOUS` | off | Let clients that do not sign in through as `User:ANONYMOUS`. |
| `--allow-insecure` | `OPENDUCT_ALLOW_INSECURE` | off | Listen beyond loopback without TLS, sign-in or rules. Only on purpose. |

Client commands (`topic`, `send`, `read`, `cluster`, `health`) take `--tls-ca`, `--tls-cert`, `--tls-key`,
`--tls-server-name`, `--sasl-mechanism`, `--user`, `--password-file`, `--token-file`
(environment `OPENDUCT_CLIENT_*`). See [security](../security.md).

