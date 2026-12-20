# Deploying OpenDuct

OpenDuct is one program (with `openduct-python` beside it for Python steps) and needs no other service: no
ZooKeeper, no separate coordination service. It runs the same on a cloud server, an edge gateway, a robot's computer
or a small device.

## More, a page each

- [Running a cluster](cluster.md): several brokers, moving partitions, and what to do when a copy is lost.
- [Logs, traces, lineage and metrics](observability.md): what a running OpenDuct writes down about itself.
- [CI/CD for workflows](cicd.md): workflows as files in Git, checked, tested and promoted.
- [Where OpenDuct keeps your work](workspace.md): the workspace folder, and an installation from before it.
- [Backup and restore](backup.md): a whole installation in one file, and back on a new machine.
- [Running OpenDuct at home](tunnels.md): webhooks, forms and chats reached from the internet through a tunnel.

## Picking a store

| Where | Store | Why |
|---|---|---|
| Tests, development, CI | `--memory` | nothing to clean up |
| One node that must not lose data: an edge gateway, a robot, a single server | its workspace (`/opt/openduct/workspace` unless `--workspace` says), or `--data-dir /var/lib/openduct` as before | durable on local disk, `fsync` before every acknowledgement; [backed up](backup.md) whole |
| Several brokers sharing one log, so losing one loses nothing | `--data-dir` and `--brokers` (see [A cluster](cluster.md#a-cluster)) | a write is acknowledged once most brokers have it on disk; the cluster carries on while most brokers are up |

## A single node

`openduct start` runs the broker and the studio together - what the container image and the OpenTofu modules run:

```sh
openduct start \
  --workspace /opt/openduct/workspace \
  --studio-listen 0.0.0.0:5480 --studio-host flows.example.com \
  --studio-tls-cert /etc/openduct/studio.pem --studio-tls-key /etc/openduct/studio.key
```

The broker then listens on `127.0.0.1:9092`, for this machine alone. `openduct serve` is the broker alone, for Kafka
clients on other machines - with TLS, sign-in and access rules, which it refuses to listen beyond the loopback
address without ([security](security.md)):

```sh
openduct serve \
  --listen 0.0.0.0:9092 \
  --advertise 10.0.0.5:9092 \
  --data-dir /var/lib/openduct \
  --tls-cert broker.pem --tls-key broker.key \
  --credentials-file users.json --acl-file rules.json
```

`--advertise` is the address clients are told to connect to (Kafka clients ask the broker where it is, then
reconnect there). It defaults to the listen address, which is wrong when listening on `0.0.0.0`: set it to an
address clients can reach.

The studio's own settings: `--studio-listen` (`127.0.0.1:5480` unless set), `--studio-host` (the names it answers
to), `--studio-url` (the address people reach it by), `--studio-tls-cert` and `--studio-tls-key`
([the studio over HTTPS](security.md#the-studio-over-https)), `--trusted-proxy`, and what runs keep (`--keep-runs`,
[runs](studio/runs.md)). `openduct start --help` lists them all. Everything it keeps is in its workspace
([where OpenDuct keeps your work](workspace.md)); `--backup-every 1d` backs it up every day
([backup and restore](backup.md)).

### As a systemd service

```ini
[Unit]
Description=OpenDuct
After=network-online.target
Wants=network-online.target

[Service]
User=openduct
Environment=OPENDUCT_WORKSPACE=/opt/openduct/workspace
Environment=OPENDUCT_BACKUP_EVERY=1d
Environment=OPENDUCT_STUDIO_LISTEN=0.0.0.0:5480
Environment=OPENDUCT_STUDIO_HOSTS=flows.example.com
Environment=OPENDUCT_STUDIO_TLS_CERT=/etc/openduct/studio.pem
Environment=OPENDUCT_STUDIO_TLS_KEY=/etc/openduct/studio.key
ExecStart=/usr/local/bin/openduct start
Restart=on-failure
# OpenDuct stops cleanly on SIGTERM: it hands its partitions over, lets requests in flight finish, releases its data.
TimeoutStopSec=30
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
```

### Containers, Kubernetes and a cloud's machine

- **One server with Docker**: `docker-compose.yml` at the top of the repository, the released image alone, closed
  by default (the studio on the server itself, reached through an SSH tunnel). The README's "Deploy on Hostinger"
  button starts it.
- **Docker Compose**: `deploy/compose`, OpenDuct with an S3 store and PostgreSQL.
- **Kubernetes**: `deploy/kubernetes/openduct.yaml`, a manifest of three nodes; or the Helm chart
  `deploy/helm/openduct`, one node or (`values-cluster.yaml`) a cluster, its secret as a file, probes as
  [Health](#health) says ([its README](../deploy/helm/openduct/README.md)).
- **The first account.** In a container the studio listens for other machines, so its first account needs the setup
  token OpenDuct writes to its output at its start (`docker logs`, `kubectl logs`: the line that begins
  `Setup token:`). See [the first account](security.md#the-first-account).
- **The broker's port.** These files start the broker with `OPENDUCT_ALLOW_INSECURE=true` and close its port off
  another way (loopback only in Compose, a network policy on Kubernetes):
  [what that leaves open](security.md#the-insecure-setting-in-the-chart-and-the-manifest), and the checklist before
  anything that matters runs on it.
- **Which image.** Each release is published twice, for amd64 and arm64:

  | Tag | What it has | Pick it when |
  |---|---|---|
  | `<version>`, `latest` | OpenDuct, with Python 3 (and venv) and Node.js (and npm) for [code steps](studio/code-steps.md) that run on them and the packages they name, kept in the workspace's `data/packages` | Workflows use packages from PyPI or npm, or might |
  | `<version>-slim`, `latest-slim` | OpenDuct alone: built-in JavaScript and Python steps only, about 180 MB smaller | Nothing needs a package: a broker, pipelines, workflows without `runtime` |

  `docker build --target slim` builds the slim one from this repository. A code step on the machine's interpreters
  keeps itself away from OpenDuct's files with Landlock: the host's kernel must have it (Linux 5.13 or newer, built
  with it, as the kernels of the major distributions are) and the container's seccomp profile must allow it. Where
  either is missing - Docker Desktop on macOS, for one, whose Linux kernel is built without Landlock - such steps do
  not run unless the admin allows them with `--allow-unconfined-code-steps`, and then they can read OpenDuct's own
  files; an installation started with `--installation-token-file` refuses that setting.
- **Where it keeps its work.** The image keeps its workspace in the volume at `/opt/openduct/workspace`; a volume
  an earlier image used at `/data` is used where it is while it is mounted there. The Kubernetes manifest and the
  chart keep `/data` as before ([workspace](workspace.md#in-a-container-on-a-server-on-kubernetes)).
- **One machine on a cloud**: the OpenTofu modules `deploy/opentofu/aws-vm`, `gcp-vm` and `azure-vm` start Debian
  with the released program as a systemd service, every port closed but to the addresses given
  ([their README](../deploy/opentofu/README.md)).

## Secrets are files

OpenDuct reads no secret from the environment: an environment variable is seen by every process the server starts,
in crash reports and in `docker inspect`. Each secret is a file instead - the cluster secret
(`--cluster-secret-file`), tiered storage's keys (`--tier-s3-access-key-file`, `--tier-s3-secret-key-file`; or a
role on AWS, which needs none), TLS keys, the users file, a client's `--password-file`, the studio's admin token
and key (`--admin-token-file`, `--studio-key-file`: [unattended setup](studio/unattended-setup.md)), and the identity
providers' client secrets, bind passwords and keys that `--sign-in-file` names
([signing in with an identity provider](studio/sign-in.md)). Docker and
Kubernetes give secrets as files under `/run/secrets` (see `deploy/compose` and `deploy/kubernetes`). A pipeline's
secrets are the studio's credentials, or on the command line a secrets file only its owner may read
([connectors](connectors.md)).

## Small and embedded devices

- **Or download.** A release's Linux programs are built against glibc 2.28, the level of Debian 10, RHEL 8 and
  Ubuntu 20.04 - and so of the systems NVIDIA's JetPack 5 and 6 are based on. That level is checked on each release;
  the programs have not been run on a Jetson board by this project. `openduct-python`, what Python steps run in,
  is in the same archive. v0.1.0 alone needs glibc 2.39 (Ubuntu 24.04 or later).
- **Build for the device.** OpenDuct builds on the board itself, or cross-compiles for its Rust target, for example
  `aarch64-unknown-linux-gnu` (64-bit ARM: Raspberry Pi 4 and 5, NVIDIA Jetson) or
  `armv7-unknown-linux-gnueabihf` (32-bit ARM). Cross-compiling needs a C cross-compiler for the board: it links
  the binary and builds the part of ring (the cryptography for TLS, sign-in and signing) that is written in C,
  which every build uses. On Debian or Ubuntu, for 64-bit ARM:

  ```sh
  sudo apt install gcc-aarch64-linux-gnu
  rustup target add aarch64-unknown-linux-gnu
  CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    cargo build --release --target aarch64-unknown-linux-gnu
  ```

  A cross-linker for the target is needed (for example `gcc-aarch64-linux-gnu` on Debian or Ubuntu).
- **Bound the disk.** Give each topic a retention (`openduct topic create ... --retention-ms`), and size segments to
  the device (`--segment-mib`): retention removes whole segments, so smaller segments free space sooner.
- **Bound the memory.** Requests are refused above `--max-request-mib`. All requests in flight together hold at
  most `--max-request-memory-mib`; past that, reading waits. Fetch answers carry at most `--max-fetch-mib`. Lower
  all three, and `--max-connections`, on a small device. For example, on a board with 512 MiB of memory:
  `--max-request-mib 8 --max-request-memory-mib 32 --max-fetch-mib 8 --max-connections 256`.
- **Flash storage.** `--fsync always` (the default) writes to the device on every acknowledged batch. On flash with
  limited write endurance, batch more records per Produce request on the producer side (`linger.ms`,
  `batch.size`) rather than turning `fsync` off. In a cluster the replicated log is always flushed before a write is
  acknowledged, whatever `--fsync` says.

## Sizing and limits

| Option | Default | What it bounds |
|---|---|---|
| `--max-request-mib` | 100 | The largest single request. A producer's batches must fit. |
| `--max-request-memory-mib` | 256 | All requests being read or handled at once. Must be at least `--max-request-mib`. |
| `--request-read-timeout-secs` | 60 | How long a request's body may take to arrive once its length has been read. |
| `--max-fetch-mib` | 55 | One Fetch answer (the first batch is always sent whole). |
| `--max-connections` | 10000 | Client connections at once. More wait for a free slot. |
| `--idle-timeout-secs` | 600 | A connection that sends nothing, or does not read its answers. |
| `--segment-mib` | 64 | Log segment size: the unit retention removes. |

Raise the open-file limit (`LimitNOFILE`, `ulimit -n`) above `--max-connections` plus the number of segments.

## Networks

The Kafka port takes TLS 1.3, sign-in (SCRAM, PLAIN, OAUTHBEARER, client certificates) and access rules, and refuses
to listen beyond the loopback address without them unless told to run insecurely; see [security](security.md).

## Schema registry

`--registry-listen 127.0.0.1:8081` (`OPENDUCT_REGISTRY_LISTEN`) serves the schema registry beside the broker; beyond
this machine it needs `--registry-token-file`. See [schema registry](registry.md).

## Health

There are two questions, and a restart needs the second one.

**Does it answer?** `openduct health --bootstrap <host:port>` asks the broker which Kafka APIs it supports and exits 0
when it answers. Use it for liveness: a broker that does not answer should be restarted.

**Can it be relied on?** `openduct health --ready` exits 0 only when the broker has joined its cluster and every
partition it holds a copy of is started, is not being rebuilt, has a leader, and is level with that leader. A broker
that has just started answers long before that is true. Use it for readiness, so that a rolling restart or a node
replacement waits for the broker that came back before it stops the next one. Taking brokers down one at a time
protects nothing if "back" means "answers".

`--ready` asks the broker's own `--metrics-listen` address (`GET /ready`: 200, or 503 with the reasons, a line each),
so the broker must be started with one. `127.0.0.1:9645` is enough, and needs no token. A broker that is not part of a
cluster is ready when it answers.

```yaml
# Kubernetes
livenessProbe:
  exec:
    command: ["openduct", "health", "--bootstrap", "127.0.0.1:9092"]
readinessProbe:
  exec:
    command: ["openduct", "health", "--ready", "--ready-address", "127.0.0.1:9645"]
```

The same standing is in the metrics: `openduct_ready`, `openduct_partitions_held`, `_pending`, `_not_started`,
`_recovering`, `_without_leader` and `_behind`. Alert on `openduct_ready == 0` for longer than a restart takes.

Do not let an orchestrator's own rolling update wait on readiness alone when you change every broker at once: if the
cluster is already without a majority, no broker becomes ready, and the change that would mend it never reaches the
others. Replace the brokers that are not ready first, then the ready ones one at a time.

## Upgrading and rolling back

A release replaces the program; what OpenDuct keeps - topics, the studio's accounts, workflows, credentials and runs -
stays on its disks and is read by the new release. Upgrade one node at a time, as [upgrades](upgrades.md) says for
the brokers: a node asked to stop hands its partitions over first, so restarting one at a time leaves no partition
without a leader, and the studio keeps answering on the other nodes.

1. Stop one node (SIGTERM, and give it 30 seconds).
2. Start it again with the new release: same workspace (or data directory), same settings. On one node, an
   `openduct backup` first keeps the way back open whatever happens ([backup and restore](backup.md)).
3. Wait until `openduct health --ready` says yes on it - joined, every partition it holds led and level - then the
   next node.

- **systemd**: replace `/usr/local/bin/openduct` and `systemctl restart openduct`. On a machine made by the
  `deploy/opentofu/*-vm` modules, `sudo openduct-upgrade <version>` does it, the release's checksum checked.
- **Docker Compose** (`deploy/compose`): set `OPENDUCT_IMAGE` to the new image, then `docker compose up -d`.
- **Kubernetes**: change the image in `deploy/kubernetes/openduct.yaml` and apply it; with the Helm chart,
  `helm upgrade openduct deploy/helm/openduct --reuse-values --set image.tag=<version>`. The StatefulSet restarts one
  node at a time and waits for each to be ready (its readiness probe is `openduct health --ready`) before the next.
- **One node** is down while it restarts: a few seconds. Webhooks sent meanwhile are refused; senders that retry
  (most apps do) deliver them once it is back.

**Rolling back** goes the same way, one node at a time with the release before - possible while the cluster has not
moved to the new release's feature level, that is until the last node is upgraded ([upgrades](upgrades.md#feature-levels)).
After that, roll forward with a release that mends what was wrong. `helm rollback openduct` takes the chart's release
before; on a machine of the OpenTofu modules the release before stays as `/usr/local/bin/openduct.previous`. A
workflow is rolled back on its own, without touching the program: `openduct workflow rollback <name>`
([CI/CD](cicd.md)).

## Stopping a broker

A broker asked to stop (`SIGTERM`, or Ctrl-C) first gives away what it leads: for each partition it leads, the
follower that is furthest along takes over, and the broker goes on answering until it has. From that moment it takes
no leadership back - it refuses any that is offered and stands for no election - however long it takes to stop. A
restart of one broker at a time therefore leaves no partition without a leader. It allows ten seconds for the hand-over
and five for the requests in flight, then stops whatever is left. Give it at least that long before it is killed
(Kubernetes' default of thirty seconds is enough).

A broker that comes back gets its partitions back: each goes to its first broker two minutes after another broker took
it over, once the returning broker has caught up - long enough that a broker that is only stopping is never handed
anything. The wait is `--hand-back-after-secs` (`OPENDUCT_HAND_BACK_AFTER_SECS`; 120 by default, 1 to 3,600):
keep it longer than a broker takes to stop.
