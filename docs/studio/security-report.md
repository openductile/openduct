# The security report

The security report lists what in a workspace - or, for the installation's admin, in every workspace and in the
installation's own settings - is weaker than it could be: each finding how bad it is (*high*, *medium*, *low*), what
it is about, what it is, and what to do. A workspace's admins make it in **Settings**, under **Security report**; it
is worked out when asked, from what is kept, and changes nothing.

A finding names things - a workflow, a credential, a person, a setting - never a value: a key written into a step is
named by its step, a credential without TLS by its name.

## What it looks for

| Code | How bad | What it is |
|---|---|---|
| `open-webhook` | high when on, low when off | A webhook trigger that asks nothing of its caller - no token, no credential to check a signature with, no list of addresses it takes calls from: anyone who knows the address starts runs. |
| `key-in-step` | high | A key or a token written into a step, where a credential belongs. |
| `plain-http` | medium | A step that sends to another machine over `http://`. |
| `runs-commands` | medium | `command` or `ssh` steps. |
| `runs-code` | low | `javascript` or `python` steps. |
| `credential-unencrypted` | medium | A credential that connects without TLS (`tls: disable`, mail with `security: none`, an `http://` address). |
| `credential-unused` | low | A credential no workflow or pipeline of its workspace names. Stores of secrets and AI credentials are named elsewhere and not counted. |
| `credential-shared` | low | A credential shared with other workspaces or people. |
| `member-without-two-factor` | medium | A workspace's admin who signs in with a password alone, where the workspace does not require two-factor sign-in. |
| `token-long-lived` | low | An API token that works for more than a year. |

And, for the installation's admin (`scope=installation`):

| Code | How bad | What it is |
|---|---|---|
| `studio-over-http` | high | The studio reached over plain HTTP from other machines (`--studio-url http://...`). |
| `cookies-not-secure` | medium | Reached over HTTPS without `--studio-secure-cookies`. |
| `admin-without-two-factor` | high | An admin of the installation who signs in with a password alone. |
| `private-network` | medium | `--allow-private-network`: workflows may reach the machine's own network. |
| `commands-on` | medium, high with a script shell | `--allow-commands`, in every workspace. |
| `agent-commands-unapproved` | high | Agents run command and ssh tools without a person approving each call. |
| `ssh-trust-first-use` | medium | `--ssh-trust-first-use`. |
| `sso-anyone` | medium | An identity provider in the sign-in file makes an account for anyone it signs in (`create: true`), with no e-mail domains named (`email_domains`). One finding for each such provider. |
| `audit-kept-here-only` | low | No [log streaming](log-streaming.md): the audit log is kept on this installation alone. |

OpenDuct has no setting that skips checking a server's certificate, so there is no finding for one: an encrypted
connection is always checked (against the system's roots, a CA given, or a certificate pinned in the credential).

## Who reads it

- A workspace's admins: their workspace's findings. Editors and viewers do not read it (`403`).
- The installation's admin, with `scope=installation`: every workspace's findings and the installation's settings.

## From a program

`GET /api/security-report` (with `x-openduct-workspace`), or `GET /api/security-report?scope=installation`:

```json
{
  "made": 1796420015, "scope": "workspace", "high": 1, "medium": 1, "low": 1,
  "findings": [
    { "severity": "high", "code": "open-webhook", "workspace": "01a242f9-f9f3-7ae1-b0f3-a44f2bc556e8",
      "target": { "kind": "workflow", "id": "01a242fa-1736-72a2-80a2-65021a92a31c", "name": "Orders" },
      "text": "Orders (on) runs for anyone who knows its webhook's address: it asks for no token, checks no signature and lists no addresses it takes calls from.",
      "fix": "Give its trigger a token callers must send, and check what arrives before acting on it." }
  ]
}
```

A program can fail a pipeline of its own on `high` above 0.
