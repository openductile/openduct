# Commands: a program here, a command over SSH

Two steps run things outside OpenDuct: `command` runs a program on the machine OpenDuct itself runs on, and `ssh`
runs a command on another server. Both are for installations on your own machines, and both are built so that a
value from an event can never become a command line.

## What the admin turns on

Nothing runs until whoever starts OpenDuct says so:

| Setting | What it allows |
|---|---|
| `--allow-commands` | `command` steps at all. Off by default. |
| `--command df=/bin/df` | One program, by a name of the admin's choosing; repeated or comma-separated for several. A step names `df`, never a path. |
| `--script-shell sh=/bin/sh` | Scripts through this shell (`sh`, `bash`, `powershell`). A script can do whatever the shell can, so none is allowed by default. |
| `--ssh-trust-first-use` | An `ssh` step may keep the host key a server shows the first time. Without it the credential must hold the key. |
| `--agent-commands-unapproved` | An agent's calls of `command` and `ssh` tools run without a person approving each. |

A [policy](policies.md) can then keep `command` and `ssh` steps from some workspaces, or all but one.

Programs run as the user OpenDuct runs as, and every workspace of the installation may run every program named: name
only what all of them may run, and run OpenDuct as a user with no more rights than that needs. The studio shows the
admin's list (`GET /api/commands`) in the step's form.

## The command step

```yaml
- name: disk
  command:
    program: df                      # the admin's name for it
    args: ["-Pk", "{{ value.path }}"]  # each item one argument, whatever it holds
    timeout: 10s
```

| Setting | |
|---|---|
| `program` | The program, by the admin's name. Or `script` with `shell` (`sh` by default). |
| `script` | A script's text. It takes no `{{ }}`: values reach it as `args` (`$1`, `$2` ...) or variables. |
| `args` | A list, each item a text with `{{ }}`; or one expression that gives the list. At most 100, 32 KiB each. |
| `input` | What the program reads on its standard input (at most 512 KiB). |
| `env` | Variables and their text. |
| `secrets` | Variables that hold a credential's field: `API_TOKEN: billing-api.token`. |
| `root`, `folder` | The folder it works in: one of the `--files-root` folders, and a path inside it. Without them, an empty folder made for the run and removed after it. |
| `timeout` | `30s` by default, at most `10m`. Past it the program, and what it started, is stopped and the step fails. |
| `max_output` | How much of each output is kept: `1MB` by default, at most `8MB`. The rest is read and let go; the result says `stdout_truncated`. |
| `memory` | The most memory it may map: `1GB` by default. Set on Linux as the program starts; not applied on other systems. |
| `fail_on_exit` | `true` by default: an exit code other than 0 fails the step. With `false` the result holds it. |
| `sample` | What a test run gives instead of running it. |

The result is `{exit_code, stdout, stderr, stdout_truncated, stderr_truncated, ms}`. The program starts with a clean
environment: `PATH` (`/usr/local/bin:/usr/bin:/bin`), `HOME` (its own folder), `LANG`, and what the step names -
nothing of OpenDuct's own, and no variable that changes how programs are found or loaded (`PATH`, `LD_...`,
`DYLD_...`, `IFS`, `ENV`, `BASH_ENV`). A test run and a preview run nothing: the step says what it would run, or
gives its `sample`. Every run is written to OpenDuct's log (`openduct::audit`) with the workflow, the step, the
program, its exit code and its time - not its arguments' values.

## The ssh step

```yaml
- name: restart
  ssh:
    credential: web-1
    command: systemctl
    args: [restart, "{{ value.unit }}"]
```

The credential is of kind `ssh` (an `sftp` one works too): `host`, `port` (22), `username`, a `password` or a
`private_key` (not protected by a passphrase), and `host_key` - the server's key as `ssh-keyscan` prints it, or its
`SHA256:` fingerprint. A server whose key is not the credential's is refused. `command` is one plain word; each
argument is quoted whole for the server's shell, taken to be a POSIX one (sh, bash, zsh). A `script` (`shell`: `sh`
or `bash`) is sent as what the shell reads, its `args` as `$1`, `$2`. `input`, `timeout`, `max_output`,
`fail_on_exit` and `sample` are the command step's; the result has the `host` too. The server is reached only on the
internet's addresses unless OpenDuct was started with `--allow-private-network`. When a command runs past its time
OpenDuct closes the connection; whether the server then stops the command is the server's to say.

## As an agent's tools

Both steps may be an agent's tools. When the tool gives no `args`, the model fills them as a list (`arguments`).
Each call then waits - up to 15 minutes - for a person: the studio shows what would run and where, with Approve and
Refuse (an editor's to answer; `GET /api/approvals`, `POST /api/approvals/<id>` with `{"approve": true}`). A refusal,
or no answer, goes back to the model as the call's result. A call that waits is held in memory by the node its run
is on: a restart ends it unanswered, and in a cluster the list shows the calls of the node that answers. An agent's
other tools that its `approve` names wait this way only where their run cannot stop to wait; in a workflow's own run,
the run waits on the log, for days if need be ([AI agents](ai-agents.md)).

**Tested** with real child processes, and against OpenSSH's `sshd` started on the test machine (macOS). Not yet run
against Windows servers or PowerShell, and the memory limit has not been exercised on Linux by a test.
