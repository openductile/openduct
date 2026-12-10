# Setting up a studio without a first visit

Unless told otherwise, the first person to open a new studio makes its owner's account. That suits a studio on
one's own machine. A studio that is open to the internet from its first minute, or that is part of a service of its
own, is set up as it starts instead, by whoever runs it, and nobody can take it over by being first.

These settings of `openduct start` do that, and set what the installation allows its workflows. Each is also an
environment variable. None is on unless given: without them a studio starts as it always has.

| Flag | Environment | What it does |
|---|---|---|
| `--setup-admin <email>` | `OPENDUCT_SETUP_ADMIN` | The installation's admin, made as it starts, with a first workspace. The first visit then makes no account. Needs `--admin-token-file`. |
| `--admin-token-file <file>` | `OPENDUCT_ADMIN_TOKEN_FILE` | A file holding the admin's token for the studio's API. Needs `--setup-admin`. |
| `--no-password-sign-in` | `OPENDUCT_NO_PASSWORD_SIGN_IN` | No password is taken: signing in with one, the first visit's setup and changing a password are refused, and members are made without one. |
| `--studio-key-file <file>` | `OPENDUCT_STUDIO_KEY_FILE` | The key credentials are sealed with comes from this file, kept outside the data directory. |
| `--script-memory-mib <n>` | `OPENDUCT_SCRIPT_MEMORY_MIB` | The memory each Code step's script may take: 512 to 65536 MiB, 1024 unless set. |
| `--scripts-at-once <n>` | `OPENDUCT_SCRIPTS_AT_ONCE` | How many scripts run at the same time. More wait their turn, in the order they came; none is refused. Any number unless set. |
| `--fastest-schedule-secs <n>` | `OPENDUCT_FASTEST_SCHEDULE_SECS` | The shortest time, in seconds, a schedule may leave between two runs. A workflow that asks for less is refused when it is saved. Any unless set. |

The two files hold secrets, so the environment names only where they are, never what they hold
([deployment](../deployment.md#secrets-are-files)).

## The admin and the admin token

```sh
openssl rand -hex 32 > /etc/openduct/admin.token    # once; keep it like a password
openduct start --data-dir /var/lib/openduct \
  --setup-admin ops@example.com --admin-token-file /etc/openduct/admin.token
```

- **As it starts**, when the studio has no accounts, it makes `ops@example.com` its admin and a first workspace,
  **My workspace**. Started again, it makes nothing more. Nodes of a cluster started together make one admin.
- **The first visit makes nothing**: the setup page is not shown, and a request to make the first account is refused.
- **The token acts as the admin** on the studio's API: `Authorization: Bearer <token>`. It sees every workspace, makes
  and removes workspaces, adds members and sets their roles, makes API tokens for a workspace, and does whatever an
  admin does in the studio. It does not sign out or change a password: those are a person's. A request with it needs
  no session and no session's token. The audit log names it as *the installation's admin token*.
- **Only that token** is taken: one that differs by a character is refused like any other. It works while the file
  is given: started without the flags, the studio takes no admin token. The file is read once, when the studio starts;
  to change the token, change the file and start the studio again.
- **Where people sign in with a password**, the admin's first password is the token itself. Sign in with it once and
  choose a password in Settings at once.
- An address that already has an account here, and is not the installation's admin, is not made one: the studio does
  not start, and says so.

A token is 32 to 256 letters, digits and signs, with no spaces.

## No passwords

With `--no-password-sign-in` the studio takes no password at all. People come in another way: a site the studio is
part of opens it for them, or a program calls it with a token. Signing in with a password, the first visit's setup
and changing a password are refused, each with a sentence saying so. Members are added with an address and a name
only. `GET /api/status` says `"password_sign_in": false`, and the studio's page shows no sign-in form.

## The studio's key in a file

The studio seals credentials with a key of its own, kept in the data directory unless said
(`studio/credentials.key`). With `--studio-key-file`, the key comes from a file instead, and the session key is
derived from it: the data directory then holds no key, so a copy of it (a backup, a disk's snapshot) opens no
credential.

```sh
openssl rand -base64 32 > /etc/openduct/studio.key   # once; not in the data directory
openduct start --data-dir /var/lib/openduct --studio-key-file /etc/openduct/studio.key
```

- The file holds 32 random bytes, as they are or written as base64 or hex. OpenDuct never makes it.
- Credentials reopen after every restart with the same file, and sessions last across it.
- **A wrong key is refused**: the studio does not start, says that the key is not the one its credentials are sealed
  with, and changes nothing. A missing file is refused the same way, and so is starting without the flag once it was
  used. Credentials are never sealed again under a new key unnoticed.
- **A studio that ran without the flag** keeps its credentials by moving its key into the file: copy
  `<data>/studio/credentials.key` to the file, then start with the flag. Started with any other key, it refuses, and
  says where the key it needs is.

## Scripts and schedules

- `--script-memory-mib` sets the memory the operating system lets each script's process take. Part of it is the
  engine's own (its code, and a stack kept for deep recursion), so it is at least 512 MiB. On Linux a script that
  takes more is stopped and its step says so; macOS keeps no such limit.
- `--scripts-at-once` keeps a small machine from running many scripts at once. A script that waits for its turn has
  all its time once it starts.
- `--fastest-schedule-secs` is checked when a workflow is saved, changed, pushed or promoted (CI/CD), or made live.
  It holds for schedules - an interval, set times, a cron expression - and for triggers that look for new items on a
  clock (a table's rows, a folder's files, a feed, a mailbox, an app's poll). A trigger at the floor is accepted.
  The message names the floor and what the workflow asked for. A workflow saved before the floor was set keeps
  running as it is, until it is changed, or made a draft and live again.

## A server open to the internet

A studio on a server reached from the internet needs no tunnel and no haste: started like this, it has its owner
before anyone can reach it. The secrets come from a `.env` file beside the compose file, and reach the container as
files under `/run/secrets`, as in `deploy/compose`:

```sh
printf 'ADMIN_TOKEN=%s\nSTUDIO_KEY=%s\n' "$(openssl rand -hex 32)" "$(openssl rand -base64 32)" > .env
chmod 600 .env
```

```yaml
services:
  openduct:
    image: ghcr.io/openductile/openduct:latest
    restart: unless-stopped
    environment:
      OPENDUCT_LISTEN: "127.0.0.1:9092"
      OPENDUCT_SETUP_ADMIN: "owner@example.com"
      OPENDUCT_ADMIN_TOKEN_FILE: /run/secrets/admin_token
      OPENDUCT_STUDIO_KEY_FILE: /run/secrets/studio_key
      OPENDUCT_STUDIO_HOSTS: "flows.example.com"
      OPENDUCT_STUDIO_SECURE_COOKIES: "true"
    secrets: [admin_token, studio_key]
    ports:
      - "127.0.0.1:5480:5480" # for the proxy on this server that ends HTTPS for flows.example.com
    volumes:
      - openduct-data:/data
secrets:
  admin_token:
    environment: ADMIN_TOKEN
  studio_key:
    environment: STUDIO_KEY
volumes:
  openduct-data:
```

Open `https://flows.example.com`, sign in as `owner@example.com` with the token (`ADMIN_TOKEN` in `.env`) as the
password, and choose a password. Keep `.env` - or at least `STUDIO_KEY` - somewhere apart from the server's disk
too: without it, the credentials kept in the studio cannot be opened.
