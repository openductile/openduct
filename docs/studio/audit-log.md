# The audit log

Every change made in a workspace is written down: who made it, what it was, to what, when, from which address, and
how it was answered. A workspace's admins read it on the **Audit log** page (under Team), search it, read further
back with **Older** (and **Newer**), 100 entries a page, and save the page shown as a CSV file (**Save as CSV**).

- **What is written:** a workflow added, saved, made live or a draft, deleted, run by hand, its failed records run again,
  pushed, promoted or rolled back; a credential added, changed or removed; the workspace's variables changed; a
  pipeline, a table, a file, a form or an
  app changed; a member added, their role changed, removed; an API token or an MCP token made or revoked; alerts and
  settings changed. A request this list does not name is written all the same, by its method and path: a new kind of
  change cannot go unrecorded.
- **A late press** on a form or an approval whose run has gone on - an old button in a messenger or an e-mail - is
  written too (`run.late-press`), with the run, the step, who pressed when they were signed in, and from where:
  nothing was taken, and the log says someone tried ([forms](forms.md)).
- **Who:** the person, by their address - or the API token, by its name, with whose it is. Never the token itself.
- **A change that was refused** is written too, with the answer it got (`403`): an attempt is worth knowing of.
- **What is not written:** a secret. An entry holds names and the few words that say what was done; a request's
  body is not kept. Reading, a test, a preview and a check change nothing and are not entries; a webhook's delivery
  or a chat's message is a run, in the workflow's history.
- **Signing in** - and a sign-in that was refused - is the installation's own log, for its admin: the same page,
  *Sign-ins*. So is each step of [two-factor sign-in](two-factor-sign-in.md#what-guards-it): a password checked with
  a code still to come, two-factor sign-in turned on or off, new recovery codes, a reset; a workspace asking everyone
  for a code is the workspace's.
- **Nobody can change it.** The studio has no request that edits or removes an entry. Each workspace's entries are
  a topic of its own on the broker (`__openduct.audit.<workspace>`), so they are on disk before the entry counts,
  the same on every node of a cluster, and a workspace's admins read their own and no other's. They are kept 400
  days.
- **From a program:** `GET /api/audit` with an admin's session, with `limit` (at most 500), `q` (words an entry
  must hold), `before` (an entry's `place`, to read further back) and `scope=installation`.
- **An entry**, as `GET /api/audit` gives it. This one is real: a workflow made live by an API token.

  ```json
  {
    "action": "workflow.turned-on",
    "target": { "kind": "workflow", "id": "01a22d4d-8037-7ea2-9b8c-004f4ba5524d", "name": "Price an order" },
    "by": { "kind": "token", "name": "CI deploy", "hint": "6PcU", "made_by": "ada@example.com" },
    "workspace": "01a22d2c-dc61-72e4-be6b-392501e6657e",
    "address": "127.0.0.1",
    "at": 1796059580000,
    "answered": 200,
    "done": true,
    "request": { "method": "POST", "path": "/api/workflows/01a22d4d-8037-7ea2-9b8c-004f4ba5524d/active" },
    "said": { "active": true },
    "place": 6
  }
  ```

  And a sign-in that was refused, from the installation's entries: `"action": "account.sign-in-refused"`,
  `"by": { "kind": "person", "email": "ada@example.com" }`, `"answered": 401`, `"done": false`.
- **Searching**: `q` takes words, and an entry is shown when it holds all of them, anywhere - `q=turned` for
  every workflow made live or a draft (`workflow.turned-on`, `workflow.turned-off`), `q=grace@example.com added` for what was added by or about that address,
  `q=refused` among the sign-ins.
- **Sent elsewhere as it is written:** the installation's admin can stream every entry to a SIEM's webhook, a
  syslog server or Sentry - see [log streaming](log-streaming.md).
- An entry is written once its request has been answered. If the broker cannot be reached at that moment, the
  entry goes to the node's own log as an error, in full.
