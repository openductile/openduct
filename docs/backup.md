# Backup and restore

`openduct backup` writes a whole installation to one file, while it runs; `openduct restore` puts that file back, on
the same machine or a new one, and the workflows run again as they did.

## What a backup holds, and what it does not

A backup is one `.tar.gz` file that any `tar` opens, readable by its owner only. It holds:

- **The log** (`data/`), caught at one moment: accounts and their password hashes, workspaces and members,
  credentials (still sealed), every version of every workflow and pipeline with its history, runs, CatchErr, data
  tables, lookup files, schedules, and every topic.
- **The workspace folder's copies** of the workflows, pipelines and files, and OpenDuct's notes on them.
- **`BACKUP.json`**, written last: when and by which release it was made, whether OpenDuct was running, every file's
  size and SHA-256, the fingerprint of the key the credentials are sealed with, and what the log holds, counted at
  the moment it was caught (workflows, versions, runs, credentials, schedules, data tables and their rows, the newest
  version saved and the newest run kept): what a [drill](#proving-a-backup-restores) checks.
- **`README.txt`**: what the file is and how to restore it.

It never holds the **key that opens the credentials** (`keys/credentials.key`), nor the one that signs sessions
(`keys/session.key`). A backup that is copied, stolen or left in a bucket opens no credential. So:

> **Restore needs the backup and a copy of `credentials.key`, kept apart from the backups.** Without the key the
> installation comes back, but every credential stays sealed and every step that uses one fails. Keep the copy in a
> password manager (`base64 < /opt/openduct/workspace/keys/credentials.key` gives it as text) or on a USB stick in
> a drawer - not beside the backups. An installation started with `--studio-key-file` needs that file instead.

`openduct backup` says this every time, naming the key's path. The session key may be kept the same way: restored
with it, people stay signed in; without it, everyone signs in again and the codes that embed the studio's pages in
another site are given out again.

## Making one

```sh
openduct backup                                   # into the workspace's backups/ folder
openduct backup --to /mnt/usb/openduct            # a folder: openduct-backup-<time>.tar.gz in it
openduct backup --to /mnt/usb/openduct.tar.gz     # a file
openduct backup --to s3://my-bucket/openduct --secrets-file /etc/openduct/backup.secrets
openduct backup --to sftp://backup@nas.example.com/backups/openduct --secrets-file /etc/openduct/backup.secrets
openduct backup --to /mnt/usb/openduct --keep 7   # and delete all but the newest 7 there
```

- **While OpenDuct runs**, the command asks it to make the backup; it catches its log at one moment, by hard links,
  while webhooks, schedules and runs go on. Whatever arrives after that moment is not in it. When OpenDuct is
  stopped, the command makes the backup itself.
- **Every backup is read back and checked** - every file against its size and SHA-256 - before it is put in its
  place, and only then are the oldest beyond `--keep` deleted. A backup that cannot be checked is not kept, and the
  command fails, saying why.
- Run it as **the account OpenDuct runs as** (`sudo -u openduct openduct backup`, `docker exec openduct openduct
  backup`): the files are that account's alone. A command run as another account is not answered by a running
  OpenDuct, and says so.
- `openduct backup --list` lists the backups in the place; `openduct backup --check <file>` checks one.
- `openduct status` shows the last backup, and the last one that failed. So does the studio, under
  **Settings > Installation**.

With `--data-dir` and no workspace, give `--to`: there is no workspace `backups/` folder to write to.

### S3 and SFTP

The place off the machine is reached with OpenDuct's own S3 and SFTP clients, the ones the
[storage steps](studio/storage.md) use. Its keys come from a secrets file (`NAME=value` a line, readable by its
owner only; OpenDuct refuses one others can read):

```sh
# /etc/openduct/backup.secrets, for s3://
access_key=AKIAEXAMPLE
secret_key=wJalrEXAMPLEKEY
region=eu-west-1
# endpoint=https://s3.example.com     for a store other than AWS (path_style=true by default then)
```

```sh
# /etc/openduct/backup.secrets, for sftp://
private_key="<the whole private key file, its line breaks written \n>"
# password=...                        instead of a key
host_key=ssh-ed25519 SHA256:U6OUa7oqJCIHb7vfkOf9T49YXSPaqzLgjgHTLGRwlBk
```

An SFTP server's key is never trusted unseen: without `host_key`, the backup is refused and the key the server
showed is printed, to be checked (on the server: `ssh-keygen -lf` of its host key) and added. To S3 a large backup
goes in parts of 8 MiB, an upload taken back if a part fails; to SFTP it is written beside its place and renamed into
it. Either way, nothing half-written ever carries a backup's name.

## On a schedule

```sh
openduct start --backup-every 1d --backup-keep 14
openduct start --backup-every 6h --backup-to s3://my-bucket/openduct --backup-secrets-file /etc/openduct/backup.secrets
```

| Setting | What it does |
|---|---|
| `--backup-every` (`OPENDUCT_BACKUP_EVERY`) | How often: `30m`, `6h`, `1d` (at least a minute). The first comes a few seconds after the start, unless one was made less than that long ago |
| `--backup-to` | Where (a folder, `s3://` or `sftp://`); the workspace's `backups/` folder unless given |
| `--backup-keep` | How many to keep there, the newest (7 unless given) |
| `--backup-secrets-file` | The secrets for `s3://` and `sftp://` |

Each is made and checked like one by hand, and its outcome is kept for `openduct status` and the studio; a failed one
is logged as an error and shown as **FAILED** there. Scheduled backups are for one node: a cluster and `--memory`
refuse them.

## Restoring

Onto a new machine, with the backup and the key:

```sh
openduct restore /mnt/usb/openduct/openduct-backup-20261213-213501Z.tar.gz \
  --workspace /opt/openduct/workspace --key-file /mnt/usb/credentials.key
openduct start --workspace /opt/openduct/workspace
```

`openduct restore` takes a file, `s3://bucket/prefix/<name>` or `sftp://user@host/folder/<name>` (with
`--secrets-file`). In this order, and stopping at the first that fails:

1. **The whole backup is checked** before anything is written: every file against `BACKUP.json`, nothing missing or
   added, the log's files all there. A damaged or cut-short backup is refused, saying so, and nothing is changed.
2. **Its release is checked** against this one ([which release restores](#which-release-restores-a-backup)): a
   backup made by a later release is refused, and so is a log this release cannot open.
3. **The key is checked** against the fingerprint in the backup: a wrong key is refused. Without `--key-file` the
   restore is refused, unless `--without-key` says to restore with the credentials sealed.
4. **The place must be empty.** A workspace (or data directory) that holds anything is refused, unless `--replace`:
   then what is there is moved aside to `<place>.before-restore-<time>`, never deleted. A running OpenDuct's place is
   always refused.
5. The backup is written beside the place, its log opened once to check it, and only then moved into the place.

Then start OpenDuct on it: workflows that were on start again, schedules carry on, webhooks answer at the same
addresses, CatchErr and every run's history are back. `--session-key-file` keeps people signed in.

### Which release restores a backup

A release reads every format of the release before it, and none of a later one ([upgrades](upgrades.md)). So:

- **The same release** restores it as it was. This is the best way: **restore on the release that made the backup,
  then upgrade as usual.** `openduct backup --check` and the backup's `README.txt` say which release made it.
- **A later release** restores it too, and says so: the installation is brought up to that release when it first
  starts, as an upgrade is.
- **An earlier release** refuses it, before anything is written: `restore it with OpenDuct <release> or later`.
- **A log too old to open** - from a release older than the last one that wrote its format - is refused, saying to
  restore it on the release that made it, start it once, and upgrade a release at a time.

### Moving to a new server

1. On the old server: `openduct backup --to /tmp/move.tar.gz`, and copy it and `keys/credentials.key` (and
   `keys/session.key`) to the new one.
2. Stop the old one, so nothing arrives there after the backup.
3. On the new server: `openduct restore /tmp/move.tar.gz --workspace /opt/openduct/workspace --key-file
   credentials.key --session-key-file session.key`, then `openduct start`.
4. Point webhooks' senders, the tunnel or the DNS name at the new server.

An installation kept in a data directory moves into a workspace the same way
([an installation from before workspaces](workspace.md#an-installation-from-before-workspaces)).

## Proving a backup restores

A backup proves nothing until it has been put back. A **drill** puts one back - in a scratch folder of its own, never
where the installation is - starts it as a [test copy](#a-test-copy) that acts on nothing outside, checks that
everything came back, and takes it all away again:

```sh
openduct backup --drill latest --key-file /mnt/usb/credentials.key        # the newest in the workspace's backups/
openduct backup --drill /mnt/usb/openduct/openduct-backup-20261213-213501Z.tar.gz --key-file credentials.key
openduct backup --drill latest --to s3://my-bucket/openduct --secrets-file /etc/openduct/backup.secrets \
  --key-file credentials.key
```

In this order, each said in the report:

1. **The archive**: read whole, every file against its size and SHA-256.
2. **The release**: one this release restores ([which release restores](#which-release-restores-a-backup)).
3. **The key**: its fingerprint is the backup's. A wrong key fails the drill there, saying so.
4. **The restore**, into the scratch folder (`--scratch`; the system's temporary folder unless given), timed.
5. **The start**: the copy started as `openduct start` starts it, on ports of its own, paused; timed.
6. **The counts**: workflows, versions, runs, credentials, schedules that are on, data tables and their rows - what
   `BACKUP.json` noted when the backup was made, against what came back. A backup made before backups counted what
   they hold skips this check, and says so.
7. **The credentials**: each opened with the key, to see that it opens. Its values are dropped at once: never shown,
   logged or written.
8. **The newest change**: the newest version saved before the backup is there, of the same definition, and the
   newest run kept; and every workflow's newest version is there whole.

It makes no run - a test copy starts none, a run would reach outside, and a test run in the editor needs a person
signed in - and the report says that check was skipped, and why. The copy is stopped, the scratch folder taken
away, and any failed check makes the command exit with an error. The installation itself is never touched: a drill
runs beside it while it works.

### The report

Every drill, passed or failed, leaves a report beside the backups - in the folder, bucket or SFTP folder it came
from, or `--to` - as `openduct-drill-<time>.json` and `openduct-drill-<time>.txt`, and keeps the newest 10 of each
(`--keep-reports`). It holds the backup's name, size and SHA-256, the release that made it and the one that drilled
it, the key's fingerprint (never the key), each check's result, the counts noted and found, and how long the
restore, the start and the checks took:

```text
OpenDuct restore drill: PASSED

  Drilled:  2026-12-14T08:00:03Z by OpenDuct 0.3.0
  Backup:   openduct-backup-20261214-075959Z.tar.gz (412 KiB), made 2026-12-14T07:59:59Z by OpenDuct 0.3.0 while it ran
  From:     /opt/openduct/workspace/backups
  SHA-256:  5be1c1b8...
  Key:      fingerprint 8d0f3c2a91b4e7d6
  Took:     restore 0.2 s, start 2.9 s, checks 0.4 s; 3.8 s in all

  passed   archive          every file as it was written (63 files, its log 1.1 MiB)
  passed   release          made by this release (0.3.0)
  passed   key              the key's fingerprint is the backup's (8d0f3c2a91b4e7d6)
  passed   restore          put back as a test copy in 0.2 s
  passed   start            started as a test copy in 2.9 s: every trigger paused, steps reaching nothing outside
  passed   counts           2 workflows, 2 versions, 14 runs, 1 credential, 1 schedule on, 1 data table (2 rows): all came back
  passed   credentials      1 opens with the key
  passed   newest version   version 1 of "Tick", saved 2026-12-14T07:59:41Z, is there as saved
  passed   newest run       the run kept 2026-12-14T07:59:58Z is there
  passed   definitions      every workflow's newest version is there whole
  skipped  test run         a test copy starts no run - a run would reach outside, and a test run in the editor needs a person signed in
```

`openduct status` shows how the last drill went, and so does the studio under **Settings > Installation**.

### On a schedule

```sh
openduct start --backup-every 1d --drill-every 7d
```

| Setting | What it does |
|---|---|
| `--drill-every` (`OPENDUCT_DRILL_EVERY`) | How often the newest scheduled backup is drilled: `1d`, `7d`. The first comes soon after the start, unless one was made less than that long ago. Needs `--backup-every` |
| `--drill-keep` | How many reports to keep beside the backups (10 unless given) |

A scheduled drill uses the installation's own key, runs beside it and its runs, and keeps its report with the
scheduled backups. A failed one is logged as an error and shown as **FAILED** in `openduct status` and the studio.

### A test copy

To look at a backup - an old workflow, a run's history - without it acting on anything:

```sh
openduct restore openduct-backup-20261213-213501Z.tar.gz --test-copy --key-file credentials.key
openduct start --workspace /opt/openduct/workspace-test-copy
```

`--test-copy` puts the backup back beside the workspace (`<workspace>-test-copy`, or `--workspace`) with a marker
beside its log, and the marker cannot be forgotten: every start of that place - a plain `openduct start`, a service
manager's - starts it as a test copy, until it is taken off. A test copy:

- **pauses every trigger**: no schedule fires, nothing is polled, no topic's records start a run and no wait is
  resumed. Webhooks, forms, chats, MCP and the Run button are answered `503`, "this is a restore test copy", and
  nothing is kept to run later: a copy that goes live never runs what was sent to it while it was a test.
- **reaches nothing outside**: every request a step makes - an app's, a model's, a messenger's, HTTP, e-mail, a
  database - is refused before it leaves, with those words; files, the web, a browser, a desktop, commands and
  steps on this machine's interpreters only say what they would do, as in a test run. Nor does it sign in to apps,
  install steps' packages, run pipelines, send alerts, or make backups and drills on a schedule. Preview and a test
  run in the editor work as anywhere.
- **runs beside the installation**: on `127.0.0.1:19092` and the studio on `http://127.0.0.1:15480` unless given
  other addresses, never as part of a cluster, and with nothing removed by age.
- **says so**: on every page of the studio, under **Settings > Installation**, in `openduct status` and when it
  starts.

To make a test copy the real installation, stop it and take the marker off; it is live from its next start:

```sh
openduct go-live --workspace /opt/openduct/workspace-test-copy
```

Then its schedules fire, its webhooks run and its steps reach the systems they name: stop the installation it was
copied from first, unless both are meant to run.

## What it does not cover

- **A cluster.** `openduct backup` and scheduled backups are for one node; a cluster's nodes each hold copies of the
  log and are refused. A cluster is kept by its copies ([cluster](cluster.md)); back up each node's disk with the
  cluster's own means.
- **What is outside OpenDuct**: the databases, buckets and services workflows reach, and files given to OpenDuct from
  elsewhere (TLS certificates, `--studio-key-file`, secrets files).
- **A backup's own copies.** Keep one away from the machine - `s3://`, `sftp://`, or a disk that is not always
  plugged in.
