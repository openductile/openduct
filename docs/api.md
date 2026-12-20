# The studio's API

Programs reach a workspace through the same API the studio's pages use. Part of it is public: workflows (their
definitions, versions and what each uses), runs, credentials by name and kind, variables, folders and tags, and
embedding (a member signed in to a frame of the studio).
Those requests are described in an OpenAPI 3.1 file that every installation serves, and they keep working from one
release to the next. The rest of the API belongs to the studio's pages and may change.

## The description

```sh
curl https://flows.example.com/api/openapi.json
```

It needs no sign-in, since it holds no workspace's data. Load it into any OpenAPI tool to browse the requests, try
them, or generate a client. It is built from the same table the studio checks requests against, and a test compares
that table with the studio's routes, so a request cannot be added, moved or dropped without the description and
this page changing too.

**Versions**: the description's `info.version` is the version of the public API (now `1.0.0`). Within a major
version, requests and answer fields are only ever added. A field or request that changes or goes comes with a new
major version and is listed in the release notes ([upgrades](upgrades.md)).

## Tokens and scopes

An admin of the workspace makes an API token in the studio under **Settings, API tokens**, choosing:

- a **role** (viewer, editor or admin, never above the admin's own). A viewer's token reads, an editor's token also
  changes. The token loses power if its maker does, and stops working if its maker leaves the workspace;
- how long it lasts (90 days unless changed, a year at most), and how many requests a minute it makes (120 unless
  changed, 1,000 at most);
- optionally, **scopes**: the parts of the public API it reaches. `workflows:read` reads workflows, `workflows`
  reads and changes them. The parts are `workflows`, `runs`, `credentials` (`credentials:read` only), `variables`,
  `folders` (folders and tags) and `embedding` (signing members in to frames on the sites the workspace names:
  [embedding](studio/embedding.md)). A token has 1 to 10 scopes, reaches nothing else, and stays within its role.
  A token without scopes reaches everything its role allows, as the studio's pages do;
- or, instead of scopes, the **workflows** it reaches: up to 10 names, or beginnings ending in `*` (`billing-*`). A
  token reaches some workflows or some parts of the API, never both.

A workspace holds at most 100 tokens.

The token is shown once. Send it as `Authorization: Bearer odapi_...`:

```sh
export OPENDUCT_TOKEN=odapi_made-up-token-for-this-example-0000000000000
curl -H "Authorization: Bearer $OPENDUCT_TOKEN" https://flows.example.com/api/workflows
```

A token never makes or revokes tokens, never signs in at an app's vendor, and never reads a credential's values.
Every request made with one is written to the log under the token's name.

Every request that changes something - a `DELETE` too - is sent as `Content-Type: application/json`, a body of at
most 1 MiB.

**Refusals** come back with their status and `{"error": "..."}` in plain words: 400 for a body that is not JSON;
401 for a token that is wrong, expired or revoked; 403 for a request beyond its role or scopes; 404 for something not
there; 409 for a conflict (running a workflow that is a draft, say); 413 for a body over 1 MiB; 415 for a change not
sent as JSON; 421 for a studio reached by a name it was not started with (`--studio-host`); 422 for something sent
wrong; 429 when the token has made its requests for the minute, with `Retry-After`; 503 when the studio cannot reach
its store.

## Examples

Make a workflow, turn it on, and run it:

```sh
S=https://flows.example.com; H="Authorization: Bearer $OPENDUCT_TOKEN"; J='content-type: application/json'
curl -sX POST $S/api/workflows -H "$H" -H "$J" -d '{
  "definition": { "name": "Big orders", "format": 2, "trigger": "manual", "steps": [
    { "name": "total", "set": { "amount": "{{ value.qty * value.price }}" } } ] } }'
# {"id": "6f1c...", "name": "Big orders", "active": false, "version": 1, ...}
curl -sX POST $S/api/workflows/6f1c.../active -H "$H" -H "$J" -d '{"active": true}'
curl -sX POST $S/api/workflows/6f1c.../run -H "$H" -H "$J" -d '{"input": {"qty": 3, "price": 50}}'
# {"accepted": true, "run": "0b9e..."}  (and "held": true, with a note, while the installation holds new runs)
curl -s $S/api/workflows/6f1c.../runs -H "$H"
# {"runs": [{"run": "0b9e...", "status": "done", "steps": [{"name": "total", "result": {"amount": 150}, ...}]}]}
```

Try a change on sample input before saving it (nothing is sent), then save it as a new version and name it:

```sh
curl -sX POST $S/api/workflows/6f1c.../test -H "$H" -H "$J" -d '{"input": {"qty": 1, "price": 9}, "definition": {...}}'
curl -sX PUT $S/api/workflows/6f1c... -H "$H" -H "$J" -d '{"definition": {...}}'
curl -sX PUT $S/api/workflows/6f1c.../versions/2/name -H "$H" -H "$J" -d '{"name": "Prices in euros"}'
curl -s "$S/api/workflows/6f1c.../compare?from=1&to=2" -H "$H"
```

Find what uses a credential before changing it, and tag the workflows of a team:

```sh
curl -s "$S/api/dependencies?credential=team-mail" -H "$H"
curl -sX PUT $S/api/workflows/6f1c.../tags -H "$H" -H "$J" -d '{"tags": ["sales", "eu"]}'
curl -s "$S/api/workflows?tag=sales" -H "$H"
```

Run a workflow's failed runs again once the cause is fixed: each from the step it failed at (the steps that had ended
are not done again), or every step from the start:

```sh
curl -sX POST $S/api/workflows/6f1c.../failed/run -H "$H" -H "$J" -d '{}'
curl -sX POST $S/api/workflows/6f1c.../failed/run -H "$H" -H "$J" -d '{"from": "start"}'
# {"queued": 3, "from": "start"}
```

Set the workspace's variables (all of them at once):

```sh
curl -sX PUT $S/api/variables -H "$H" -H "$J" -d '{"values": {"region": "eu-west", "free_over": "100"}}'
```

## Requests

| Request | Scope | Role | What it does |
|---|---|---|---|
| `GET /api/workflows` | `workflows:read` | viewer | The workspace's workflows |
| `POST /api/workflows` | `workflows` | editor | Make a workflow |
| `GET /api/workflows/{id}` | `workflows:read` | viewer | A workflow and its newest definition |
| `PUT /api/workflows/{id}` | `workflows` | editor | Save a new version of a workflow |
| `DELETE /api/workflows/{id}` | `workflows` | editor | Delete a workflow |
| `POST /api/workflows/{id}/active` | `workflows` | editor | Turn a workflow on or off |
| `POST /api/check` | `workflows` | editor | Check a definition without saving it |
| `GET /api/workflows/{id}/versions` | `workflows:read` | viewer | A workflow's versions, newest first |
| `GET /api/workflows/{id}/sheet` | `workflows:read` | viewer | A workflow's handover sheet: one page in plain words, made from its newest version |
| `PUT /api/workflows/{id}/versions/{n}/name` | `workflows` | editor | Name a version, with a note |
| `GET /api/workflows/{id}/compare` | `workflows:read` | viewer | Two versions side by side |
| `POST /api/workflows/{id}/versions/{n}/restore` | `workflows` | editor | Make an older version the newest |
| `GET /api/workflows/{id}/uses` | `workflows:read` | viewer | What a workflow uses, and what uses it |
| `GET /api/dependencies` | `workflows:read` | viewer | What uses a credential, app, workflow, variable, topic, table or file |
| `POST /api/workflows/{id}/draft` | `workflows` | editor | Make a new workflow, switched off, from the calls an agent made in one run |
| `GET /api/runs` | `runs:read` | viewer | The newest runs of every workflow |
| `GET /api/workflows/{id}/runs` | `runs:read` | viewer | A workflow's newest runs |
| `POST /api/workflows/{id}/run` | `runs` | editor | Start a run of a workflow that is on |
| `POST /api/workflows/{id}/a2a` | `runs` | editor | A JSON-RPC request of A2A 1.0 to a workflow its chat trigger serves to other agents |
| `GET /api/workflows/{id}/a2a/.well-known/agent-card.json` | `runs:read` | viewer | The A2A agent card of a workflow its chat trigger serves to other agents |
| `POST /api/workflows/{id}/test` | `runs` | editor | Try a workflow on sample input or the newest item its trigger finds, sending nothing |
| `POST /api/workflows/{id}/preview` | `runs` | editor | Preview a workflow on the last input, the newest item its trigger finds, or a sample |
| `GET /api/workflows/{id}/metrics` | `runs:read` | viewer | How a workflow's runs went, step by step |
| `GET /api/workflows/{id}/shape` | `runs:read` | viewer | What is kept of the shape of each step's answer: the fields the workflow reads, and their kinds |
| `POST /api/workflows/{id}/shape/accept` | `runs` | editor | Accept an answer's new shape: what was kept of a step's answer is learned again |
| `GET /api/workflows/{id}/failed` | `runs:read` | viewer | The runs of a workflow that failed |
| `POST /api/workflows/{id}/failed/run` | `runs` | editor | Run a workflow's failed runs again, from the step each failed at or from the start |
| `GET /api/workflows/{id}/waiting` | `runs:read` | viewer | A workflow's runs waiting for a form or an answer |
| `GET /api/runs/file` | `runs:read` | viewer | A file a run made, as a download |
| `GET /api/links` | `runs:read` | viewer | The workspace's file links that still work: never their addresses |
| `DELETE /api/links/{id}` | `runs` | editor | Revoke a file link: its address answers nothing from then on, and its file is taken away |
| `GET /api/credentials` | `credentials:read` | viewer | Credentials by name and kind: never a value |
| `GET /api/variables` | `variables:read` | viewer | The workspace's variables |
| `PUT /api/variables` | `variables` | editor | Set every variable of the workspace |
| `GET /api/folders` | `folders:read` | viewer | The workspace's folders and tags |
| `POST /api/folders` | `folders` | editor | Make a folder |
| `PUT /api/folders/{id}` | `folders` | editor | Rename a folder or move it |
| `DELETE /api/folders/{id}` | `folders` | editor | Delete a folder, moving what is in it up |
| `PUT /api/workflows/{id}/folder` | `folders` | editor | Move a workflow to a folder |
| `PUT /api/workflows/{id}/tags` | `folders` | editor | Set a workflow's tags |
| `PUT /api/credentials/{name}/tags` | `folders` | editor | Set a credential's tags |
| `GET /api/tags` | `folders:read` | viewer | The workspace's tags, with how many have each |
| `PUT /api/tags/{tag}` | `folders` | editor | Rename a tag everywhere it is |
| `DELETE /api/tags/{tag}` | `folders` | editor | Take a tag off everything that has it |
| `POST /api/embed/sessions` | `embedding` | editor | A frame of the studio, signed in as a member |

Credentials are made and changed in the studio only, as they hold secrets. The API lists them by name and kind, with
the names of their fields, and never a value.

## Beyond the public API

These requests are the studio's own: they take a signed-in session (with its `x-openduct-csrf` token) or the
installation's admin token, which acts as the installation's admin - never an `odapi_` token - and may change
between releases.

**Workspaces and their members**

| Request | Who | What it does |
|---|---|---|
| `GET /api/workspaces` | anyone signed in | The workspaces the person is in, with their role in each |
| `POST /api/workspaces` `{name}` | the installation's admin, or its admin token | Make a workspace (a name of 1 to 100 characters) |
| `PUT /api/workspaces/{id}` `{name}` | the workspace's admins | Rename it |
| `DELETE /api/workspaces/{id}` | the installation's admin, or its admin token | Delete it: 409 while one of its workflows is live ("make the workspace's workflows drafts first"), and for the installation's last workspace |
| `GET /api/workspaces/{id}/members` | the workspace's admins | Its members and their roles |
| `POST /api/workspaces/{id}/members` | the workspace's admins | Add a member |
| `PUT /api/workspaces/{id}/members/{user}` | the workspace's admins | Change a member's role (admin, editor or viewer) |
| `DELETE /api/workspaces/{id}/members/{user}` | the workspace's admins | Remove a member; an admin cannot remove themselves (409) |

The admin token is the one [unattended setup](studio/unattended-setup.md) gives. Other pages document the studio's
own requests of their part: [the installation's API](studio/installation.md), [keep nothing](studio/keep-nothing.md),
[what models cost](studio/cost.md), [embedding](studio/embedding.md), [e-mail's suppression list and sending
domain](studio/email-and-messengers.md#the-studios-requests-for-e-mail) and the approvals of an agent's browser actions
([browser](studio/browser.md)).
