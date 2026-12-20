# Where OpenDuct keeps your work

Everything an installation of OpenDuct keeps is in one folder, its **workspace**: the workflows, pipelines and
lookup files as plain files, the log they are kept in, the keys, OpenDuct's own log and its backups. Copy the
folder's backups somewhere safe and the installation can be put back on another machine
([backup and restore](backup.md)).

## Where it is

OpenDuct says it on the first line it prints:

```text
OpenDuct <version>: workspace /opt/openduct/workspace (the default for a service on Linux)
```

`openduct status` says it again, with what each folder holds and how big it is; the studio shows the same under
**Settings > Installation** to the installation's admin.

Give the folder with `--workspace <folder>` (or `OPENDUCT_WORKSPACE`), on `openduct start`, `serve`, `status`,
`backup` and `restore` alike. Without it, OpenDuct uses the place made for it on the system:

| System | For a service, or an account that may write there | For a person without rights to that place |
|---|---|---|
| Linux, macOS, and the container image | `/opt/openduct/workspace` | `~/OpenDuct/workspace` |
| Windows | `C:\OpenDuct\workspace` (on the system drive) | `%USERPROFILE%\OpenDuct\workspace` |

The first column is used when the folder is there and OpenDuct may write in it, or when OpenDuct may make it;
otherwise the second. A person trying OpenDuct on a laptop therefore gets `~/OpenDuct/workspace`; a service set up
by an administrator gets the machine's place. OpenDuct never chooses a place under `/usr` (where packages put
programs, not data) and refuses one given there; `/usr/local` is allowed.

A Mac has no `/opt` until an administrator makes it. To give OpenDuct the machine's place on a Mac, once:

```sh
sudo mkdir -p /opt/openduct
sudo chown "$(id -un)" /opt/openduct
```

Without it, OpenDuct on a Mac uses `~/OpenDuct/workspace`. The Mac's Shared folder, beside the accounts' home
folders, is not used: every account on the Mac may write in it, so another account could make the folder first and
read what OpenDuct writes.

## What is in it

```text
/opt/openduct/workspace/
  README.txt     what each folder holds
  workflows/     one file a workflow, in a folder for each workspace of the studio
    my-workspace/
      orders.yaml
  pipelines/     one file a pipeline, the same way
  files/         each studio workspace's lookup files, as plain files
  data/          the log: every topic, and what the studio keeps in it - never change it by hand
  keys/          credentials.key opens the credentials; session.key signs people's sessions
  logs/          OpenDuct's own log, a file a day, with traces and lineage
  backups/       what openduct backup writes, unless told to write elsewhere
  .openduct/     OpenDuct's own notes on this folder
```

- **`data/`** holds what the studio keeps: accounts (password hashes), credentials (sealed with the key in `keys/`),
  every version of every workflow and pipeline, runs and their history, CatchErr, data tables, and every topic. It
  is a log of segments and indexes, not files to edit ([storage](storage.md)).
- **`keys/`**, **`logs/`**, **`backups/`** and **`.openduct/`** are readable by the account OpenDuct runs as
  only (mode 0700), and so is the workspace folder itself when OpenDuct makes it.
- **Python and Node.js packages** that code steps name are kept in `data/packages`
  ([code steps](studio/code-steps.md)).

## Workflows, pipelines and files as plain files

The log in `data/` is where OpenDuct keeps a workflow: its versions, who changed it and when, whether it is on. The
files in `workflows/`, `pipelines/` and `files/` are faithful copies of it, written again after every change, made
anywhere - in the studio, with `openduct workflow push`, or in the folder. There is one source of truth, and the
folder always shows it.

A workflow's file is the one `openduct workflow pull` writes, in the same format as for [CI/CD](cicd.md): YAML, the
workflow's settings and steps, and `on: true` when it is on. A pipeline's file is its YAML source. A lookup file is
the file itself, at its path.

**A file changed by hand is taken in**, within a few seconds, as the next version, the same as a change saved in the
studio - checked first, the same way. Its history says it came from the workspace folder and from which file.

| What is done in the folder | What OpenDuct does |
|---|---|
| A workflow's file changed, and it checks | A new version, shown in the studio and run from then on; on or off as `on:` says |
| A change that does not check (a step that does not exist, a formula that does not parse) | Nothing: the workflow stays as it was, the file stays as the person left it, and `openduct status` (and the studio's Settings) says which file and why. Put it right and it is taken in |
| The file changed in the folder and the workflow changed in the studio, both before OpenDuct saw either | The studio's version stays; the file is written again from it, and the person's text is kept beside it as `orders.yaml.mine-<time>`, never lost |
| A new `.yaml` file in a workspace's folder | A new workflow, off until it is turned on; its file is then written again under its own name |
| A workflow's file deleted | Nothing is deleted: the file is written again. Delete a workflow in the studio or with `openduct workflow` |
| A workflow's `name:` changed in its file | Refused, saying so: rename it in the studio |
| A file in a locked workspace (one a promotion writes to, [CI/CD](cicd.md)) | Refused: such a workspace changes only by promotion |
| A pipeline's file changed | The pipeline's next source, checked first; restarted if it is running |
| A lookup file changed, added or replaced | Taken in as that workspace's file at that path |

What is not kept from a hand edit: comments and the layout of the YAML. The file is written again in OpenDuct's own
layout once the change is taken in, so a comment written in it is gone. Keep notes in a step's `note:`.

In a cluster, each node keeps the copies in its own workspace folder; a change taken in on one node is in the log
every node reads, exactly as a change saved in the studio, and every node's folder shows it.

## An installation from before workspaces

Nothing moves on its own. An installation made by an earlier release keeps working where it is:

- **`--data-dir <dir>` alone** works exactly as before: the log, `studio/` (the keys), `logs/` and `packages/` in
  that one folder, and no workspace folder. The first line says so: `data directory /var/lib/openduct (no workspace
  folder: openduct status says where everything is)`. `openduct backup` needs `--to` then, and writes its notes in
  `.openduct/` inside the data directory; nothing else is added.
- **Neither given**, an installation of an earlier release is found where it was kept: `openduct-data` in the
  folder OpenDuct is started in (the command line's old default), and `/data` on Linux (the container image's). The
  first line says which.
- **Both given**: the log stays in the data directory - with its keys and its log, when it held an installation
  already - and the workflows, pipelines, files and backups are in the workspace.
- **A data directory given as `--workspace`** is refused, saying to give it as `--data-dir`: OpenDuct does not
  rearrange it.

| Before | With `--data-dir` | In a workspace |
|---|---|---|
| The log | `<dir>/` | `<workspace>/data/` |
| The keys | `<dir>/studio/` | `<workspace>/keys/` |
| OpenDuct's own log | `<dir>/logs/` | `<workspace>/logs/` |
| Packages for code steps | `<dir>/packages/` | `<workspace>/data/packages/` |
| Workflows, pipelines, files as plain files | none | `<workspace>/workflows/`, `pipelines/`, `files/` |
| Backups | where `--to` says | `<workspace>/backups/`, or where `--to` says |

**To move an installation into a workspace**, back it up and restore the backup there:

```sh
openduct backup --data-dir /var/lib/openduct --to /var/backups/openduct
# stop OpenDuct, then:
openduct restore /var/backups/openduct/openduct-backup-<time>.tar.gz \
  --workspace /opt/openduct/workspace --key-file /var/lib/openduct/studio/credentials.key \
  --session-key-file /var/lib/openduct/studio/session.key
openduct start --workspace /opt/openduct/workspace
```

The data directory is left as it was; remove it once the workspace runs as it should.

## In a container, on a server, on Kubernetes

- **The container image** keeps the workspace at `/opt/openduct/workspace`, a volume: mount one there
  (`-v openduct-workspace:/opt/openduct/workspace`). A volume an earlier image used at `/data` is still used where
  it is when it is mounted there. [`docker-compose.yml`](../docker-compose.yml) and
  [`deploy/compose`](../deploy/compose) mount both.
- **A machine of the OpenTofu modules** keeps it in `/opt/openduct/workspace`; one they set up before keeps
  `/var/lib/openduct` ([deployment](deployment.md#containers-kubernetes-and-a-clouds-machine)).
- **The Kubernetes manifest and the Helm chart** run a cluster and keep `OPENDUCT_DATA_DIR=/data`, as before.

## More

- [Backup and restore](backup.md): what a backup holds, and putting it back on a new machine.
- [Running OpenDuct at home](tunnels.md): webhooks, forms and chats reached from the internet.
- [CI/CD for workflows](cicd.md): the same files in Git, checked and promoted.
