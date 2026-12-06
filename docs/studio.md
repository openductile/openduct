# The studio and workflows

New to it? [Your first workflow](tutorials/first-workflow.md) builds one step by step, with screenshots.

`openduct start` runs the broker and, beside it, the **studio**: a page in the browser where workflows are built,
tried and watched. A workflow is a trigger and a list of steps. It runs on the broker underneath - each workflow
reads its own topic as a consumer group - so it keeps what Kafka-style storage gives: nothing lost on a crash, runs
spread over the nodes of a cluster, and each event kept until it has been handled.

```sh
openduct start --data-dir /var/lib/openduct
# OpenDuct is running.
#   Studio:  http://127.0.0.1:5480
```

The first visit makes the owner's account. A studio that other machines can reach (`--studio-listen 0.0.0.0:5480`, a
container) also asks for the setup token OpenDuct writes to its output at its start: see
[the first account](security.md#the-first-account). Everything else is in the page.

## A page for each part

- [Triggers](studio/triggers.md): what starts a workflow: a webhook, a schedule, a topic, a form, a chat, a new e-mail, file or database row, an app's event.
- [AI agents](studio/ai-agents.md): a model that works towards a goal over several turns, with the tools and the memory you give it.
- [The chat](studio/chat.md): a chat page of the workflow's own, on its address or on your site.
- [Answers from your documents](studio/documents.md): keep documents, find the passages nearest a question, and answer from them with their sources.
- [Files between steps](studio/files.md): how a file is passed from step to step, read, converted and sent.
- [SQL databases](studio/sql-databases.md): read and write MySQL, SQL Server and PostgreSQL, and start a workflow from a new or changed row.
- [Storage: folders, servers, archives and Redis](studio/storage.md): files on SFTP and FTP servers, in S3 and other stores, in archives, and values in Redis.
- [Web pages: read, pick out, crawl, sitemaps and feeds](studio/web-pages.md): fetch a page, pick values out of it, crawl a site, read sitemaps and feeds.
- [Email and messengers](studio/email-and-messengers.md): read and send mail from any mailbox, and send to Slack, Telegram and the other messengers.
- [Forms and runs that wait](studio/forms.md): a form that starts a workflow, and runs that wait for an approval, an answer or a time.
- [Runs: failures, data, what is kept and time saved](studio/runs.md): one workflow for the failures of many, values saved with a run to find it by, what a history keeps and shows, the time runs save.
- [Keep nothing](studio/keep-nothing.md): an installation that keeps no record values - run outlines only - or run data and tables, switched by its admin while it runs.
- [The audit log](studio/audit-log.md): who changed what in a workspace, and when.
- [Holding runs, usage and activity](studio/installation.md): the installation's own API, for whoever runs it: hold new runs during maintenance without losing what comes in, read counts of runs, AI tokens and bytes, and see whether anything is running. It limits nothing.
- [MCP: tools for AI assistants, and from them](studio/mcp.md): offer workflows to AI assistants as tools, and use other servers' tools in a workflow.
- [Data tables](studio/data-tables.md): a workspace's own tables: rows a workflow reads, adds and changes.
- [Commands: a program here, a command over SSH](studio/commands.md): run a program on the machine OpenDuct runs on, or a command on another server over SSH.
- [Code steps](studio/code-steps.md): JavaScript and Python built in, or on the machine's own Python and Node.js with any package at an exact version.
- [A browser, for the sites with no API](studio/browser.md): a real Chrome or Chromium that a step, or an agent's `browse` tool, acts on as a person would.
- [Computer use: a model works a desktop](studio/computer-use.md): a model works a desktop the admin runs, from pictures of it, for programs with no API and no web page.

## Workspaces and people

- A **workspace** holds workflows, credentials, lookup files and runs. Its topics are its own: a workflow's topic
  is kept as `w.<workspace>.<name>`, so two workspaces never read each other's messages.
- **Members** have one of three roles: **Admin** (members too), **Editor** (builds and runs), **Viewer** (looks).
  The installation's admin sees every workspace, and may hold new runs for the whole installation: see
  [holding runs](studio/installation.md).
- **Alerts**: a workspace's admin chooses where failed runs are told - Slack, Microsoft Teams, Google Chat, Discord,
  Telegram or WhatsApp.

## Steps

| Family | Steps |
|---|---|
| Data | Set fields, Filter (only if), Branch (if / else), Switch (several ways), Loop (for each), List tools (keep, sort, de-duplicate, limit), Group and summarise, Merge (append, join, match as an inner, left, right, outer or anti join, pair, combine, choose the branch that ran), Date and time, Look up a file: see [data steps](studio/data-steps.md) |
| AI | Ask AI (one form whatever the model: OpenAI, Anthropic, Google Gemini, Mistral, Groq, OpenRouter, Together, Azure OpenAI, Amazon Bedrock, DeepSeek, xAI, a model on this machine through Ollama or LM Studio, or any compatible endpoint; its answer can be held to a JSON schema), Classify text and Sentiment (each category's or label's steps run), Extract fields, Summarise, Embed text: see [AI steps](ai-steps.md) |
| AI | Ask AI (one form whatever the model: OpenAI, Anthropic, Google Gemini, Mistral, Groq, OpenRouter, Together, a model on this machine through Ollama or LM Studio, or any compatible endpoint), Embed text |
| AI agents | AI agent: a model that uses tools over several turns to reach a goal, with memory ([below](studio/ai-agents.md)) |
| Data stores | Query a database (SQL on PostgreSQL; with pgvector, the texts nearest a question), Write to a topic |
| SQL databases | MySQL (and MariaDB), SQL Server: see [SQL databases](studio/sql-databases.md) |
| Messages | Send an e-mail (through your own mail server), the messengers, and every [app](apps.md) |
| Code | A snippet of your own, run in a locked-down process: no environment, no files but its input and output, limits on its memory, CPU time and processes, stopped after 60 seconds. Or on the machine's own Python or Node.js with packages from PyPI or npm, up to 10 minutes: see [code steps](studio/code-steps.md) |
| Calls | HTTP request (any API, signed in with a credential or an app's own: see [the HTTP step](studio/http.md)), Run a workflow (another of the workspace, its result used), Respond to webhook (a body or a file; see [answering the caller](studio/triggers.md#answering-the-caller)) |
| MCP | MCP tool: a tool of any MCP server called, or its tools listed ([below](studio/mcp.md)) |
| OpenDuct | The studio's own API: the workspace's workflows, their runs (each one's status, error and AI tokens) and metrics; a run started, a workflow turned on or off - with an API token ([below](#the-openduct-step)) |
| Control | Wait, Stop (end the run, or fail it with a reason) |
| Control | Wait (a while, until a time, or for a call to its one-time address), Ask with a form, Ask for approval, Stop (end the run, or fail it with a reason) |
| Data tables | Data table (get, count, add, update, add or update, delete rows), Keep between runs: see [Data tables](studio/data-tables.md) |
| Files | Extract from a file, Convert to a file, File details: see [files between steps](studio/files.md) |
| Web | Read a web page: a page's text, fields picked by CSS selectors, a site crawled, a sitemap, a feed - see [web pages](studio/web-pages.md) |
| Commands | Command (a program on the machine OpenDuct runs on), SSH (a command on another server): see [commands](studio/commands.md) |
| Browser | Browser (a real Chrome or Chromium the admin runs): see [a browser](studio/browser.md) |

Each step names what it needs with [formulas](formula-guide.md): `value` is the event that started the run,
`steps.<name>` what an earlier step gave, `trigger` how the run started, in a loop `item` and `index`, and
`vars.<name>` one of the workspace's [variables](#variables). A text
field takes text, with [formulas](formula-guide.md) between `{{` and `}}` - `Order {{ value.id }} is late`. A condition, a list or a
computed value is one formula - `{{ value.total > 100 }}`.

**When a step fails:** it is tried again as often as its *Tries* say, with a wait between. A step added in the studio
that reaches outside - a service, a model, an app, a database, a messenger - starts with three tries, five seconds
apart, because the commonest failure lasts a moment; change or remove them under *When it fails*. An agent starts
with one: tried again, it would do again what its tools already did. A step written in a file has the tries the
file gives it, one unless it says. If it still fails, the
run either stops and sends its record to **CatchErr** (by default), or carries on with the next step.

## Building and trying

- **The canvas** shows the trigger and the steps; a branch, a switch and a loop show their own steps inside them.
- **A step's window** has three parts: **Input** (what the step can read - the sample input, each earlier step's
  result from the last test, how the run started; a field clicked goes into the box being written in, and a field
  the step names that is not there is said), **Settings**, and **Output** (what it gave in the last test).
- **Test** runs the workflow on a sample input and sends nothing: each step shows what it would have done.
  **Preview** does the reads for real (AI answers, GETs, lookups) and only shows the writes. **Run for real** runs the
  sample input as a real event.
- **What a test answers with.** So the steps after a request go through a list or read a field as they will in a
  real run, a test answers an app's action with **the app's own example answer**: the result of its recorded
  exchanges (`apps/<id>/tests/*.yaml`, as the action reads the vendor's answer; a recording made with the
  credential's sign-in first). An HTTP step answers with the **sample answer** you give it (`sample:`, the body of an
  answer like the API's, at most 64 KiB; `{status: 200, headers: {}, body: <sample>}`); without one it shows what it
  would send, as before - and so does an app with no recording of the action. Each such step is marked **sample
  answer, nothing sent**, with the request it would have sent beside it (in the run's JSON: `sample` and `request`
  beside `result`). A preview is not changed: its reads are real.
- **A table not made yet.** A test reads a table the workspace does not have as an empty one, with the columns the
  step gives it: a read finds nothing, a write is worked out and shown. The step says "the table leads does not exist
  yet: this test used an empty one" (`note`, beside its result), and the test goes on. A real run still fails there,
  plainly: "there is no table leads: make it under Tables".
- **Templates**: workflows to start from, by category.
- **Versions**: every save is a version; any one can be opened again.

## Running

- **Runs at once**: a workflow has up to `runs_at_once` runs going (10 unless it says, 1 to 50). Events with the same
  key run one after another, in order.
- **Nothing lost**: a run is kept in the workflow's history - and its record sent to CatchErr if it failed - before
  its place on the topic is committed. A crash repeats a run; it never skips one. Each event runs at least once.
- **Runs** shows each run, step by step, with what each gave and how long it took. **CatchErr** holds the records
  of runs that failed, to run again once the cause is fixed.
- **What runs keep and show**: one workflow can look after the failures of many (`on_failure`); a *Save with the
  run* step keeps values the Runs page finds runs by (`order=A-1`); `keep_runs` says how long, how many, and of which
  runs only the steps are kept; `hide_values` shows runs without their values; `time_saved` adds up on the dashboard.
  See [runs](studio/runs.md).
- **A run that never started**: a failed run says so itself; a workflow that stops starting says nothing. So a
  workflow that is on and has a schedule is watched: when a run's time has passed (with a margin of half the time to
  the next run, two minutes at the least and an hour at the most) and none started, the dashboard shows a critical
  alert and the workspace's messengers are told. For any other trigger - a webhook, a mailbox, a topic - say how
  often it runs at the least with `expect_run_every: 1d` (one minute to 366 days) at the top of the workflow, and a
  silence longer than that is told the same way: the service that calls it lost its address, a sign-in ran out. The
  count starts at its last run, or at the last time it was saved or turned on. The watch runs in the studio: on a
  single node that is down, nothing is there to tell - a cluster's other nodes carry on.
- **A run that takes too long**: `timeout: 10m` at the top of a workflow (one second to 3 hours, the most any run
  takes) stops a run that takes longer, in the middle of the step it is on, and it fails - with the failure alerts,
  CatchErr and the workflows started by its failure that any failed run has. Time a run spends waiting for a form,
  an approval or a time to come is not counted; its time starts again when it goes on. The studio sets it in the
  window of what starts the workflow (*Stop a run after*).
- **In a cluster** every node runs the studio, shows the same, and shares the runs: see
  [deployment](cluster.md#the-studio-and-workflows-in-a-cluster).

## Custom apps

A workspace can have apps of its own, beside those OpenDuct carries: the **Apps** page, under Connect.

1. **Add an app.** Choose what it is made from: an API description's address (OpenAPI 3.0 or 3.1, or Swagger 2.0,
   as JSON or YAML), a description file of up to 12 MB, an MCP server's address (with a token to list its tools, used
   once and not kept), or an app.yaml written by hand. Give it a name - lowercase letters, digits and `_`: what its
   steps are called - and, if you like, the name it is shown by.
2. **Look.** The page shows what the app would be: the actions proposed, the best ticked (ranked as `openduct app
   from-openapi` ranks them, [apps](apps.md#which-operations-become-actions)), each operation that cannot be one with
   why; the sign-ins, a sign-in at the vendor not offered (it needs the installation's own registration, so is for the
   apps an installation adds); the quality report against the bar of 80; and what is not done. Untick what you do not
   want and **Look again**.
3. **Save the app.** Its steps are offered in this workspace's builder at once, as any app's are; add a credential of
   its kind under Credentials, and use it in a step.

The list shows each app's actions, its score and where it was made from. **Change** edits its app.yaml (checked
again, its recorded tests run again; its name stays), **app.yaml** saves it as a file - to share it, or to add it to an
installation's `--apps-dir` - and **✕** removes it (workflows that use it stop working). Only editors and admins add,
change and remove apps; viewers see them.

A custom app is the workspace's alone: another workspace does not see it, cannot name it in a step, and cannot use
its kind of credential. It reaches only the hosts it declares, through the same rule as every request (this
machine's own network refused unless the studio allows it); it has no triggers yet; a workspace has at most 200, each
with at most 100 actions. See [apps](apps.md#custom-apps) for the rules and the API.

## Credentials

A credential holds what a step needs to reach a service: an API key, a token, a mail server's password, a
database's address. It is sealed when it is kept and never shown back; a test reads it as `•••`.

- **Apps signed in at the vendor** (Google, Microsoft 365, QuickBooks, Xero, GitHub, LinkedIn, X): the installation
  registers with the vendor once - its own client id and secret, under *Settings → App sign-ins* - and each workspace
  then presses **Connect**. OpenDuct takes no part beyond the installation's own registration, and renews tokens as they run out.
  See [apps](apps.md#signing-in-with-oauth-20).
- **No secret in an environment variable.** The studio keeps credentials sealed in the cluster; OpenDuct's own
  secrets (the cluster secret, storage keys, a password) come from files: see
  [deployment](deployment.md#secrets-are-files).
- **This machine's own network**: a workflow may not reach private addresses (the machine itself, the local network,
  cloud metadata) unless the installation allows it (`--allow-private-network`).
- **Databases** (MySQL, SQL Server, PostgreSQL): the server, who signs in and how TLS is checked - see
  [database credentials](studio/sql-databases.md#database-credentials).
- **A mailbox** (`imap`): the server, who signs in with a password or an OAuth token kept fresh - see
  [a mailbox, over IMAP](studio/email-and-messengers.md#a-mailbox-over-imap).
- **Any API, for the HTTP step**: a bearer token, a header, a key in the query, headers of your own, HTTP basic or
  digest, any OAuth 2.0 service (a person presses **Sign in** for an `authorization_code` one) or OAuth 1.0a - see
  [signing in](studio/http.md#signing-in).
- **A webhook's callers**: a user name and password, a bearer token, a header, or a JWT checked with a token signing
  key (below) - see [signing in a webhook's callers](studio/triggers.md#signing-in-a-webhooks-callers).
- **A token signing key** (`jwt`): a shared secret, or a private key and its public key, for signing and checking JSON
  Web Tokens - see [JSON Web Tokens](studio/data-steps.md#json-web-tokens); for a webhook's callers, also the issuer
  and audience their tokens must have.

## Variables

A variable is a named value every workflow of a workspace reads: a region, a support address, a threshold, the
address of a test server. A formula reads it as `vars.<name>` - `{{ vars.support_email }}`, or
`{{ value.total >= Value(vars.free_shipping_over) }}` - so a value that changes is changed once, on the
**Settings** page under *Variables*, and the next run reads it. Each workspace has its own, so a development
workspace and the production one it promotes to can hold different values under the same names.

- Every member sees them; editors and admins change them. A change is in the [audit log](studio/audit-log.md).
- Each is text: a number or `true` is kept as its text, and `Value(vars.limit)` reads it as a number again. A
  variable not set is blank, so `{{ Coalesce(vars.region, "eu-west") }}` gives a fallback.
- A name is letters, digits and `_`, starting with a letter or `_`; at most 200 variables, each value at most 4 KiB,
  64 KiB together.
- **Not for secrets.** A test run and a preview read them as a live run does, and they are shown as they are: an
  API key or a password is a [credential](#credentials).
- `openduct workflow test` on the command line has none: each is blank.

```yaml
name: Late orders
format: 2
trigger: manual
steps:
  - name: tell
    set:
      to: "{{ vars.support_email }}"
      late: "{{ value.days_late > Value(Coalesce(vars.late_after_days, \"3\")) }}"
```

## From the command line

```sh
openduct workflow check orders.yaml                       # its trigger, every step, every expression
openduct workflow test orders.yaml --input events.jsonl   # one run per line, sending nothing, step by step
```

A workflow is a YAML (or JSON) file, so it can be kept and reviewed in your own repository too.
Against a running studio, with an API token: `openduct workflow pull`, `diff`, `push`, `rollback` and `promote`
([CI/CD for workflows](cicd.md)).

## CI/CD: API tokens, environments and Git

A workspace's workflows can be built in one workspace and delivered to the next by people or by CI; see
[CI/CD for workflows](cicd.md) for the command line and the ready-made CI.

- **API tokens** (Settings, its admins): for CI and other programs, each with a name, a role (at most the maker's),
  an expiry (90 days unless said, at most a year) and optionally the workflows it reaches; shown once, kept only as
  its SHA-256, and revoked with a click - within a few seconds on every node of a cluster. A token acts as its maker
  would, limited to its role: a maker who loses the role, or leaves the workspace, takes the token's power with
  them. A token with workflow scopes makes only the CI/CD requests (pull, diff, push, rollback, promote); a token
  never makes tokens, nor signs in at an app's vendor. Each makes at most 120 requests a minute unless its maker
  said, counted on each node.
- **Environment** (Settings): the workspace marked as development, test or production, with an order. The switch
  *Changes only by push or promotion* keeps people's edits out: in such a workspace a workflow is added, changed or
  deleted only by a push, a promotion, a rollback or Git (it can still be turned on and off).
- **Promote** (the editor's button): the workflow, as saved, copied to an environment after this one - checked
  first, then done. The target must have every credential, lookup file, data table and other workflow it names;
  nothing secret is copied. A new workflow arrives off.
- **Git** (Settings): the repository, Save to Git, Deploy from Git, the webhook a push to the branch calls and its
  secret (shown once), and what the last deploy did ([Git sync](cicd.md#git-sync)).
- **Versions** shows where each came from: the studio, a push, a promotion, a rollback or Git, and the token.

### The openduct step

A workflow can use the studio's own API with one of these tokens, kept as a credential of kind `openduct`: list the
workspace's workflows or read one, list a workflow's runs or every workflow's (`list_runs`), read a run, read a
workflow's metrics (its last runs by status, their time, the AI tokens they used), start a run, turn a workflow on
or off. It may do what the token may - a viewer's reads; an editor's also runs and turns workflows on and off - and
reaches its own workspace only; its requests are checked, limited and written to the audit log as the token's. The
studio the run is in answers it itself, so a studio on this machine's own address needs no `--allow-private-network`.

A list of runs gives each run's id, workflow, status, error, start (`at`, milliseconds), time, the step that failed
and the AI `tokens` its steps used, with `count` and `tokens` in all; `status` and `since` keep only some. One
workflow's newest 50 runs are read unless `limit` says more (at most 500); every workflow's, the newest 300 in all.
A run's steps come by name only: their results hold the run's data, and come only with `steps: true`. A test run
sends nothing; a preview reads for real and shows a run started or a workflow turned on or off without doing it.

```yaml
# Every 15 minutes: a workflow whose runs today used more than its share of AI tokens is turned off.
- name: today
  openduct: { credential: studio, action: list_runs, since: "{{ Today() }}" }
- name: over
  javascript:
    code: |
      const used = {};
      for (const r of steps.today.runs) used[r.workflow.id] = (used[r.workflow.id] || 0) + r.tokens;
      return Object.keys(used).filter(id => used[id] > 2000000);
- name: off
  for_each:
    items: "{{ steps.over }}"
    steps:
      - openduct: { credential: studio, action: turn_off, workflow: "{{ item }}" }
```

A workflow can turn itself off, or start itself: what it does to itself, it does as the token, as any other caller
would.
