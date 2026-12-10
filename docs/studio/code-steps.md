# Code steps: built in, or on this machine's Python and Node.js

A `javascript` or `python` step runs code of your own. It runs in one of two places:

| Runs on | What it can do | What it needs |
|---|---|---|
| **Built in** (the default) | The language alone (Python with the computing part of its standard library). No files, no network, no packages. Safe for anyone to write. | Nothing: the engines are inside OpenDuct. |
| **This machine's Python or Node.js** (`runtime: python`, `runtime: node`) | Any package from PyPI or npm, at the version you name, and the network: an SDK, a client for an API, a parser, a date library. | Python 3.9 or newer with venv, or Node.js 18 or newer with npm, on the machine OpenDuct runs on. The container image has both. |

Both are given the same things and answer the same way: `value` (what came in), `steps` (the earlier steps'
results), `trigger`, and in a loop `item` and `index`. JavaScript `return`s its answer (it may `await`); Python sets
`result`. `console.log` and `print` are kept as the step's logs.

## Built in

```yaml
- name: cost
  javascript: |
    const base = { CA: 9, US: 12 }[value.country] ?? 25;
    return { cost: base + Math.max(0, Math.ceil(value.weight_kg) - 1) * 2.5 };
```

Limits: 10 seconds unless the step sets `timeout` (up to 60 s), 1 GiB of memory, 256 KiB of code, a 4 MiB answer.
[Adding your own functions](../extending.md#a-code-step) says more of what the sandbox allows.

## On this machine's Python or Node.js, with packages

```yaml
- name: next_working_day
  python:
    runtime: python
    packages: [python-dateutil==2.9.0.post0, holidays==0.62]
    code: |
      from dateutil import parser, relativedelta
      import holidays
      day = parser.isoparse(value["due"]) + relativedelta.relativedelta(days=1)
      while day.weekday() >= 5 or day in holidays.country_holidays("US"):
          day += relativedelta.relativedelta(days=1)
      result = {"next": day.date().isoformat()}

- name: when
  javascript:
    runtime: node
    packages: ["dayjs@1.11.13", "lodash@4.17.21"]
    code: |
      import dayjs from "dayjs";
      const _ = require("lodash");
      return { at: dayjs(value.created).format("YYYY-MM-DD"), tags: _.uniq(value.tags) };
```

- **Packages are named at one exact version**: `name==version` for Python (`requests[socks]==2.32.3` with extras),
  `name@version` for npm (`@scope/name@1.2.3`). A range (`>=2`, `^1.0`), a tag (`latest`), an address or a path is
  refused when the workflow is read. At most 50 packages a step.
- **They are installed when the workflow is saved** - never during a run - on each node of a cluster, into an
  environment of their own: a Python venv, or a Node.js folder with its `node_modules`. Every step that names the
  same set on the same interpreter shares it. The step's editor shows where they stand: installed (and what the lock
  holds), being installed, or why they could not be. `openduct packages install workflow.yaml` installs a file's
  packages ahead of time, `openduct packages list` shows what is installed, and `openduct packages forget <id>`
  drops an environment so it is resolved anew.
- **Locked.** The first install resolves the packages and their dependencies and keeps a lock: every package at its
  version, with the SHA-256 (pip) or SHA-512 (npm) of its file. Installing the same set again - on another node, or
  after its folder was removed - installs from that lock, each file checked against its hash: a package published
  again with different contents is refused, not installed.
- **JavaScript** may `import` packages in its first lines (ES modules) and `require` them anywhere (CommonJS).
- **Packages that must be compiled** install when the machine can build them (a compiler, the libraries they need);
  most popular ones come ready-made for Linux and macOS. When one cannot be built, the editor says so.
- **The network is open** to these steps: their packages reach the services they are for. A step that only computes
  is better written built in.
- **A test run and a preview do not run them**, since they may reach other systems: they give the step's `sample`
  (what it answered once, written by you), or say what would run.
- **Limits:** 30 seconds unless `timeout` says otherwise (up to 10 minutes); `memory` (1GB unless set, up to 16GB,
  on Linux); a 4 MiB answer; 64 KiB of logs. A step past its time is stopped, with whatever it started.
- `state: true` (the workflow's state) is for built-in steps only: a step that may reach other systems is never run
  twice to settle a change made meanwhile.

### What the step can and cannot reach

Each run is a process of its own, started with a clean environment: `PATH`, `HOME` and `TMPDIR` (its own working
folder), `LANG`, and the machine's proxy settings if it has any - no variable of OpenDuct's, no key or token. Its
working folder is removed when it ends.

On **Linux** the process gives up, before the interpreter starts, every file but what it needs (Landlock, Linux 5.13
or newer): it reads only the system's programs and libraries, the few files of `/etc` that name servers,
certificates and time zones, the interpreter, its own packages and its working folder - and writes only that folder.
It cannot read OpenDuct's data folder, the studio's keys, a TLS key, a token, password or credentials file, the
cluster secret, or any file or folder OpenDuct was given by a setting; nor another process's memory or environment
(on Linux 6.12 or newer it cannot signal OpenDuct either). The installs run the same way, writing only the
environment being made.

**Where a step cannot be confined** - macOS, Windows, a Linux kernel without Landlock, a container whose seccomp
profile refuses it, Docker Desktop on macOS (whose Linux kernel is built without it) - no such step runs unless the
admin starts OpenDuct with `--allow-unconfined-code-steps` (or `OPENDUCT_ALLOW_UNCONFINED_CODE_STEPS=true`). OpenDuct
tries each interpreter that way at its start: without the setting, the step's editor says why steps cannot run and how
to allow them. With it, a step runs with the rights of the user OpenDuct runs as and **can read OpenDuct's own data,
keys and tokens**, and whatever else that user can read; OpenDuct says so at its start, in its log and in the editor
of every such step. Use it only where everyone who writes workflows may see all of that - building workflows on your
own laptop, say. Where the system can confine steps the setting changes nothing.

This holds on macOS too, so that one rule covers every system: a laptop needs the setting as Docker Desktop does.

An installation **started with `--installation-token-file`** refuses the setting and does not start with it: there
a step must never reach the installation's token or its data.

The step runs as the user OpenDuct runs as (in the container image, `openduct`, uid 10001); the image does not switch
to another user for it, which would need OpenDuct to run with rights to change users.

## What the admin sets

| Setting | What it does |
|---|---|
| `--python-interpreter /usr/bin/python3` | The Python steps with `runtime: python` run on. Default: `python3` on the PATH. `off` turns them off. |
| `--node-interpreter /usr/local/bin/node` | The Node.js steps with `runtime: node` run on. Default: `node` on the PATH. `off` turns them off. |
| `--npm /usr/local/bin/npm` | npm, which installs Node.js packages. Default: beside Node.js, or on the PATH. |
| `--python-index https://pypi.example.com/simple/` | Where Python packages come from (a simple index). Default: PyPI. |
| `--npm-registry https://npm.example.com/` | Where npm packages come from. Default: the npm registry. |
| `--allow-unconfined-code-steps` | Run these steps where they cannot be kept away from OpenDuct's files, with the rights of the user OpenDuct runs as (see above). Off by default; refused with `--installation-token-file`. |

Each has an `OPENDUCT_*` variable of the same name. At its start OpenDuct says which interpreters it found, at which
versions; the step's editor shows the same, or what to install when one is missing. Environments are kept in the
data folder's `packages` folder.

## When something goes wrong

The editor and the run say it in plain words, for example:

- `requests==9.9: the package index has no such version (it has 2.31.0, 2.32.3)`
- `left-pad@9.9.9: the registry has no such version`
- `a package file is not the one installed before - its SHA-256 differs from the lock (shout==2.0): nothing was
  installed`
- `this machine has no Node.js 18 or newer for steps: install it (node, with npm), or the admin names it with
  --node-interpreter /path/to/node`
- `this system cannot keep the step away from OpenDuct's files (only Linux can, with Landlock), so steps on this
  machine's Python and Node.js are not run. An admin may run them anyway with --allow-unconfined-code-steps, and they
  can then read OpenDuct's own files`
- `this machine's Python cannot make environments for packages: install python3-venv (Debian, Ubuntu)`
- `the script ran longer than 30 s: it was stopped`
