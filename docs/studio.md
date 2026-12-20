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
[the first account](security.md#the-first-account). A studio open to the internet from its first minute, or part of a
service of its own, is set up as it starts instead: see
[setting up a studio without a first visit](studio/unattended-setup.md). Everything else is in the page.

A password typed for an account - the first one, at sign-in, a new one in Settings, a first one for someone added
in Members - is hidden as it is typed; the button beside it (*Show password*, then *Hide password*) shows it and
hides it again, and a browser's password manager still finds the field. A credential's secret is never shown back.

## Finding your way

- **The side** starts folded to a rail of icons, with the workspaces in a column beside it. The column's own button
  (a panel with `<`) hides it, and the current workspace's mark in the rail shows it again. » opens the side with
  every page's name, « folds it back; *Settings → Appearance → The side* chooses for this browser. A narrow window
  folds it by itself.
- **Its pages**: Dashboard; **Build** (Workflows, Pipelines, Templates, New workflow); **Watch** (Runs, and Logs for
  the installation's admin); **Connect** (Credentials, Files, Tables, Apps); **Team** (Members and the audit log, for a
  workspace's admins); and **Workspaces**. At its foot: who is signed in, light or dark, Settings and Sign out.
- **Find** (Ctrl+K, or ⌘K on a Mac) opens a page or a workflow by its name.
- **Tabs.** Each page and workflow opened stays open as a tab, Dashboard always first, until it is closed (×, or a
  middle click); ‹ and › bring the tabs that do not fit into view. *Settings → Appearance → Open tabs* closes all but
  Dashboard.
- **Long lists come in pages** of 50 (templates, 24 cards), the pager at the top right of the page.
- [Pipelines](pipelines.md#in-the-studio) read a topic, change each message and write another;
  [Logs](observability.md#logs) is OpenDuct's own log.

## A page for each part

- [Triggers](studio/triggers.md): what starts a workflow: a webhook, a schedule, a topic, a form, a chat, a new e-mail, file or database row, an app's event - or [several of them](studio/triggers.md#several-triggers-on-one-workflow), each run saying which.
- [AI agents](studio/ai-agents.md): a model that works towards a goal over several turns, with the tools and the memory you give it.
- [A conversation that fills in fields](studio/intake.md): the questions a request needs answered, asked one message at a time - the model reads, rules decide.
- [The chat](studio/chat.md): a chat page of the workflow's own, on its address or on your site.
- [Answers from your documents](studio/documents.md): keep documents, find the passages nearest a question, and answer from them with their sources.
- [Files between steps](studio/files.md): how a file is passed from step to step, read, converted and sent.
- [Pictures](studio/pictures.md): a picture resized, cropped, converted and compressed, for each place it goes.
- [E-invoices](studio/e-invoices.md): XRechnung, Peppol BIS, Factur-X and ZUGFeRD invoices read into one shape and checked; and an invoice a model or OCR read, checked by rules (`invoice_check`).
- [SQL databases](studio/sql-databases.md): read and write MySQL, SQL Server and PostgreSQL, and start a workflow from a new or changed row.
- [MongoDB](studio/mongodb.md): find, insert, update, delete and aggregate the documents of a collection.
- [LDAP directories](studio/ldap.md): search, add, change and delete people and groups in OpenLDAP, Active Directory and other directories.
- [Storage: folders, servers, archives and Redis](studio/storage.md): files on SFTP and FTP servers, in S3 and other stores, in archives, and values in Redis.
- [Web pages: read, pick out, tables, crawl, sitemaps and feeds](studio/web-pages.md): fetch a page, pick values out of it, read its tables as rows, crawl a site, read sitemaps and feeds.
- [Email and messengers](studio/email-and-messengers.md): read and send mail from any mailbox, and send to Slack, Telegram and the other messengers.
- [Forms and runs that wait](studio/forms.md): a form that starts a workflow, and runs that wait for an approval, an answer or a time.
- [Runs: failures, data, what is kept and time saved](studio/runs.md): one workflow for the failures of many, values saved with a run to find it by, what a history keeps and shows, the time runs save.
- [A goal with a number](studio/goals.md): what a workflow is for, measured at the end of each run and held to a target; a run that missed is said, counted and sent on.
- [Kept cases](studio/cases.md): inputs a workflow is tried on, each with what is expected; run with one command, two versions compared on them, and run before a workflow goes live.
- [What a run cost](studio/cost.md): a run's AI tokens in money, by a price list the installation's admin sets - empty until then - worked out when the run is read and never kept with it.
- [Testing safely](studio/testing-safely.md): a development or test workspace reaches only the people on its test list, by every path, and holds every other send with what it would have sent; `[TEST]` marks, calendar attendees taken off, production accounts refused, test customers tracked, and Try the guard.
- [Keep nothing](studio/keep-nothing.md): an installation that keeps no record values - run outlines only - or run data and tables, switched by its admin while it runs.
- [The audit log](studio/audit-log.md): who changed what in a workspace, and when.
- [Holding runs, usage and activity](studio/installation.md): the installation's own API, for whoever runs it: hold new runs during maintenance without losing what comes in, read counts of runs, AI tokens and bytes, and see whether anything is running. It limits nothing.
- [Finding and keeping work in order](studio/organising.md): folders and tags for workflows and credentials.
- [Embedding the studio in your site](studio/embedding.md): the studio in a frame of a site you name, signed in.
- [Two-factor sign-in](studio/two-factor-sign-in.md): a code from an authenticator app after the studio's password, or one of ten recovery codes; a workspace's admins can ask it of everyone in it.
- [Signing in with an identity provider](studio/sign-in.md): people sign in through OpenID Connect, Entra ID, SAML, an LDAP directory (Active Directory, OpenLDAP) or a proxy in front of the studio (Cloudflare Access, Google IAP, Pomerium, oauth2-proxy, Authelia, Authentik, Tailscale), with roles from their groups.
- [The security report](studio/security-report.md): what in a workspace, or the installation, is weaker than it
  could be, and what to do.
- [Policies](studio/policies.md): which kinds of steps, apps and kinds of credentials the workspaces may use.
- [Log streaming](studio/log-streaming.md): audit entries and finished runs sent as they happen to a webhook, a
  syslog server or a Sentry project.
- [MCP: tools for AI assistants, and from them](studio/mcp.md): offer workflows to AI assistants as tools, and use other servers' tools in a workflow.
- [Shared workflows](studio/shared-workflows.md): one workflow that other workflows, a website and agents call, with a contract held for every caller - its input checked before anything runs, its answer required, a retry's key, and the version that answered.
- [Data tables](studio/data-tables.md): a workspace's own tables: rows a workflow reads, adds and changes.
- [Commands: a program here, a command over SSH](studio/commands.md): run a program on the machine OpenDuct runs on, or a command on another server over SSH.
- [Code steps](studio/code-steps.md): JavaScript and Python built in, or on the machine's own Python and Node.js with any package at an exact version.
- [A browser, for the sites with no API](studio/browser.md): a real Chrome or Chromium that a step, or an agent's `browse` tool, acts on as a person would.
- [Computer use: a model works a desktop](studio/computer-use.md): a model works a desktop the admin runs, from pictures of it, for programs with no API and no web page.
- [A handover sheet for each workflow](studio/handover-sheet.md): one page in plain words, made from the workflow itself - what it is for, what starts it, what it reads and sends, its cases, what happens when something fails, how it is tested and what it relies on.
- [Pricing rules and quotes](studio/pricing.md): promotions, payment and delivery rules in a data table the business edits; a `price` step that prices a cart exactly with a breakdown; quotes kept under an id and honoured until they expire.

## Workspaces and people

- A **workspace** holds workflows, their runs, credentials, lookup files, data tables, pipelines, variables and apps
  of its own. Its topics are its own: a workflow's topic is kept as `w.<workspace>.<name>`, so two workspaces never
  read each other's messages.
- **Making, renaming and deleting one.** The installation's admin makes a workspace with **+** beside *Workspaces*.
  A workspace's **…** menu (on its row, under the pointer) renames it, for its admins - as *Settings → Workspace →
  Name* does - and deletes it, for the installation's admin, asking first. A workspace with a live workflow is not
  deleted (make its workflows drafts first), nor is the installation's last one. With two or more, *All workspaces*
  shows them all at a glance.
- **Members** have one of three roles: **Admin** (members too), **Editor** (builds and runs), **Viewer** (looks) -
  or a [custom role](studio/roles.md) of the workspace's own, such as a Builder who changes workflows but does not
  turn them on. The installation's admin sees every workspace, and may hold new runs for the whole installation: see
  [holding runs](studio/installation.md).
- **Alerts**: a workspace's admin chooses where failed runs are told - Slack, Microsoft Teams, Google Chat, Discord,
  Telegram or WhatsApp.

## Steps

The list of steps to add (*Add a step*, or the **+** between two steps) has these groups; its search finds a step
or an app by any word.

| Group | Steps |
|---|---|
| AI | Ask AI (one form whatever the model: OpenAI, Anthropic, Google Gemini, Mistral, Groq, OpenRouter, Together, Azure OpenAI, Amazon Bedrock, DeepSeek, xAI, a model on this machine through Ollama or LM Studio, or any compatible endpoint; its answer can be held to a JSON schema), Embed text, Classify text and Sentiment (each category's or label's steps run), Extract fields, Summarise, Guard a text, Transcribe audio, Make a picture, Read a text aloud: see [AI steps](ai-steps.md). Fill in fields by conversation: see [a conversation that fills in fields](studio/intake.md). AI agent and Agent memory: see [AI agents](studio/ai-agents.md). Ask your documents: see [answers from your documents](studio/documents.md). Use a computer: see [computer use](studio/computer-use.md) |
| Data | Set fields, List tools (keep, sort, de-duplicate, limit), Group and summarise, Merge (append, join, match as an inner, left, right, outer or anti join, pair, combine, choose the branch that ran), Date and time, Look up a file, JSON Web Token, Markdown and HTML, Compare lists (two, or what changed since last time), Only new items, Find the row people meant (written as text for now), Save with the run: see [data steps](studio/data-steps.md). Query a database (PostgreSQL; with pgvector, the texts nearest a question), MySQL, SQL Server: see [SQL databases](studio/sql-databases.md). MongoDB: see [MongoDB](studio/mongodb.md). LDAP directory: see [LDAP directories](studio/ldap.md). Data table, Keep between runs: see [data tables](studio/data-tables.md). Split text, Vector store: see [answers from your documents](studio/documents.md). Extract from a file, Convert to a file, Make a PDF, File details: see [files between steps](studio/files.md). Change a picture: see [pictures](studio/pictures.md). Read an e-invoice: see [e-invoices](studio/e-invoices.md). Files on a server or a folder, Zip and unzip, Redis: see [storage](studio/storage.md) |
| Logic | Filter (only if), Branch (if / else), Switch (several ways), Loop (for each, its items one after another or several at once), Branches at once, Repeat until good: see [steps at the same time](studio/flow-control.md) |
| Calls and topics | HTTP request (any API, signed in with a credential or an app's own: see [the HTTP step](studio/http.md)), Write to a topic, Respond to webhook (a body or a file; see [answering the caller](studio/triggers.md#answering-the-caller)), MCP tool ([MCP](studio/mcp.md)), Call a device ([Device Connect](connectors/device_connect.md#the-device_connect-step)), Read a web page ([web pages](studio/web-pages.md)), Use a browser ([a browser](studio/browser.md)), Run a command, Run a command over SSH ([commands](studio/commands.md)), and the [apps](apps.md) that are not messengers |
| Messages | Send an e-mail (through your own mail server), Mailbox (IMAP), Telegram, Slack, Discord, Teams, Google Chat, WhatsApp ([email and messengers](studio/email-and-messengers.md)), and the messaging apps |
| Code | Code: JavaScript, Code: Python - a snippet of your own, run in a locked-down process: no environment, no files but its input and output, limits on its memory, CPU time and processes, stopped after 60 seconds. Or on the machine's own Python or Node.js with packages from PyPI or npm, up to 10 minutes: see [code steps](studio/code-steps.md) |
| Control | Run a workflow (another of the workspace, its result used), Wait (a while, until a time, or for a call to its one-time address), Ask with a form, Ask for approval ([forms and runs that wait](studio/forms.md)), Chat message ([the chat](studio/chat.md)), Stop (end the run, or fail it with a reason) |

The studio's own API - the workspace's workflows, their runs (each one's status, error and AI tokens) and metrics; a
run started, a workflow made live or a draft - is the `openduct` step, with an API token ([below](#the-openduct-step)).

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

- **The header**: the workflow's name (click it to rename: Enter saves, Escape puts it back), what starts it (click
  to change it), and its views - *Build*, *Runs*, *CatchErr*, *Versions*, *Uses*. In Build: **Preview** and
  **Run**. Then the **Draft**/**Live** switch, **Promote** (where there is an environment after this one), **Save**, the document button
  and **Delete** (asked first: *Delete it* or *Keep it*).
- **Draft or live.** A workflow is a **draft**, which nothing starts but Preview and Run, or **live**, its trigger starting
  runs: the switch in its header (`active` in the API).
- **The canvas** shows the trigger (several side by side) and the steps; a branch, a switch and a loop show their own
  steps inside them.
- **A step's window** has three parts: **Input** (what the step can read - what the trigger really gave the last
  preview or run, each earlier step's result from it, how the run started; a field clicked goes into the box being written in, and a field
  the step names that is not there is said), **Set** (its settings), and **Output** (what it gave last time),
  labelled in blue, orange and green. What the input and the output show is coloured by type, and a formula in a box
  shows as an orange chip. **Preview** and **Run** in its Output pane run the whole workflow and show this step. The
  round handle on the border of Input and of Output hides that pane, to give the settings room, and shows it again;
  the choice is kept in this browser. Its foot says *Not saved yet* or *All saved*, beside **Done** and **Save**.
- **Preview and Run**, the same two for every workflow, whatever starts it and whatever its steps do - what to read
  and change is the steps' own, never a button. Both run the workflow as it is being edited, saved or not, draft or
  live, on **what its trigger really gives** - never on a made-up record:
  - a trigger that checks an app for new items (Gmail's new email, a sheet's new row): the newest one the app has
    now, asked once as its first check would ask, and given to the run as a live run gets it. It is kept nowhere,
    not in what the trigger has seen, so the live trigger carries on as it was;
  - started by hand, or on a schedule: nothing, as such a run starts;
  - any other (a webhook, a form, a topic): the last real record it was given, where the installation keeps them;
    with none yet, it says so.

  **Preview** does the reads for real (a model's answers, GETs, lookups) and shows each change without making it.
  **Run** makes the changes: it labels the email, adds the row. Neither keeps a run in the history (Run is in the
  [audit log](studio/audit-log.md)); a workflow that hides its runs' values is tried only live. In the API:
  `POST /api/workflows/{id}/preview` and `POST /api/workflows/{id}/run` with `"here": true` (without it, a run of a
  live workflow is queued, as before); either may name its own record (`"input"`).
- **From step to step.** A step's window has arrows to the step before and the step after, in the canvas's order,
  branches and loops included; **Move** puts the step a place earlier or later in its own list.
- **Its credential, there.** Beside a step's **Credential**, **New** makes one in a window over the step's (its kind
  already the step's), picked for the step once kept; **Check** asks the service as the step would - an app by an
  action that only reads (Gmail lists its labels), a model's service by the models it lists - through a preview, so
  nothing is written, and says what came back in words. A credential whose sign-in at the service never finished, or
  ran out, says so with **Connect**: the service's sign-in opens in a window of its own, and the step's window picks
  the credential and checks it once it is back. The browser must let the studio open that window.
- **When a step failed**, its Output pane offers what can be done: **Connect** or **Check** its credential, and
  **Ask the assistant to fix it** (where the assistant is), which puts the step's name and error - an email address in
  it left out - in the assistant's box for you to send.
- **Using its output.** *Use it in a later step*, under the output, lists each field the step gave back; a click
  copies the formula a later step reads it by (`{{ steps.find.labels[0].name }}`), and **Copy as JSON** the whole of
  it. An app's action says beside its settings whether it reads or writes, what it gives back and where the app's own
  documentation is. *Its last runs* lists the step's part in the workflow's latest runs; **Show** shows one in place
  of the last test.
- **Its own tools**, beside Move: **On/Off** switches the step off - it stays in the workflow, drawn faded, and does
  not run ([`off: true`](studio/flow-control.md#switch-a-step-off-off)); the copy button puts a copy just after it, it
  and the steps inside it under new names (`send_copy`), what they read of each other following; and the code button
  shows the step as text, YAML as the workflow's file has it, to change there and **Apply** (Ctrl/⌘ + Enter).
- **What a test run answers with** - a test run of the API (`POST /api/workflows/{id}/test`), of a kept case or of
  `openduct workflow test`, not the editor's Preview and Run, which use the real system. So the steps after a
  request go through a list or read a field as they will in a real run, a test run answers an app's action with **the app's own example answer**: the result of its recorded
  exchanges (`apps/<id>/tests/*.yaml`, as the action reads the vendor's answer; a recording made with the
  credential's sign-in first). An HTTP step answers with the **sample answer** you give it (`sample:`, the body of an
  answer like the API's, at most 64 KiB; `{status: 200, headers: {}, body: <sample>}`); without one it shows what it
  would send, as before - and so does an app with no recording of the action. Each such step is marked **sample
  answer, nothing sent**, with the request it would have sent beside it (in the run's JSON: `sample` and `request`
  beside `result`). A preview is not changed: its reads are real.
- **A table not made yet.** A test run (as above) reads a table the workspace does not have as an empty one, with the columns the
  step gives it: a read finds nothing, a write is worked out and shown. The step says "the table leads does not exist
  yet: this test used an empty one" (`note`, beside its result), and the test goes on. A real run still fails there,
  plainly: "there is no table leads: make it under Tables".
- **Notes and groups**: *Add a note* (top left of the canvas) writes a note beside the diagram, level with the step
  it is about, or with what starts the workflow; *Group steps* draws a named frame around steps that belong together.
  Each has a colour (yellow, blue, green, orange or grey) and opens again with a click, to change or remove it. They
  are saved with the workflow, so they come with it in a pull, a push and its versions, and a run never reads them:
  a workflow runs the same with them as without. In the file:

  ```yaml
  notes:
    - text: Prices come from the rates file, updated every Monday.
      step: rate            # beside this step; without one, beside what starts the workflow
      colour: yellow
  groups:
    - name: Tell the customer
      steps: [email_them, text_them]
      colour: blue
  ```

  Limits: 100 notes of up to 2,000 characters, 50 groups of up to 200 steps; a group names steps the workflow has,
  each step in one group at most.
- **As a document**: the header's document button lays the workflow out as a page - its name, description, whether
  it is a draft or live, its version; what starts it; each step in order, numbered, with its branches, loops and
  tries; the settings that are set, its kept cases and notes - as it is in the editor, saying so when that is not
  saved. **Save as PDF** prints it with the browser, under the workflow's name; **Close** or Escape puts it away.
- **Templates**: workflows to start from, by category.
- **Versions**: every save is a version; any one can be opened again, named, compared with another side by side, or
  restored as the newest ([versions](studio/organising.md#versions-named-side-by-side-restored)).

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
  See [runs](studio/runs.md). A `goal` says what each run should achieve, with a number, and each run records whether
  it was met: see [a goal with a number](studio/goals.md).
- **A run that never started**: a failed run says so itself; a workflow that stops starting says nothing. So a
  live workflow with a schedule is watched: when a run's time has passed (with a margin of half the time to
  the next run, two minutes at the least and an hour at the most) and none started, the dashboard shows a critical
  alert and the workspace's messengers are told. For any other trigger - a webhook, a mailbox, a topic - say how
  often it runs at the least with `expect_run_every: 1d` (one minute to 366 days) at the top of the workflow, and a
  silence longer than that is told the same way: the service that calls it lost its address, a sign-in ran out. The
  count starts at its last run, or at the last time it was saved or made live. The watch runs in the studio: on a
  single node that is down, nothing is there to tell - a cluster's other nodes carry on.
- **A reminder set aside**: what to look at before a workflow goes live (an open webhook, a step with no plan for
  when it fails, a long workflow...) shows as a red count on the workflow - in its header, its tab, its tile and on
  *Workflows* in the side - and its list opens by itself when the workflow is made live or **Promote** is pressed.
  Each can be set aside there with **Ignore** (*show again* brings them back), which writes
  `looked_at: [long-workflow]` (a kind, or `no-failure-plan:tell` for one step) at the top of the workflow when it is
  saved. It is then not said again - in the studio, by `workflow check` or by a push - until it is taken out.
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

- **Apps signed in at the vendor** (Google, Microsoft 365, QuickBooks, Xero, GitHub, LinkedIn, X): the credential's
  form asks for the **Client ID** and **Client secret** of your app at the vendor, and shows the redirect address to
  give that app, with a Copy button; **Connect** then sends you to sign in there. The client is the credential's, as a
  key is, and the tokens are kept beside it and renewed as they run out. See [apps](apps.md#signing-in-with-oauth-20).
- **More access for a connection there is.** An app with more than one way in - Gmail's that reads and sends, and
  Gmail's that sorts mail too - lists them under **Access** when its connection is changed; choosing another and
  **Connect again** signs in at the vendor once more, with the client the connection has, and it is the same
  connection with its new access: same name, nothing removed, every workflow that uses it unchanged. A token's renewal
  cannot add access: the vendor asks the person again. `POST /api/oauth/start` with `"update": true`.
- **Renaming a credential.** **Rename** on its row gives it a new name and says which workflows use it: each gets a new
  version that names the new name (a step's or a trigger's `credential`, a retrieval step's `embed_with` and
  `answer_with`), nothing else changed in it. Its tags and the alert channels follow it, and a trigger that checks for
  new items through it goes on where it was rather than starting from the rename. A pipeline that names it in its text
  (`secret:NAME`) holds the rename back, saying which, as the rename cannot change that text; a name a formula works
  out in the run is left as it is. The old name is gone after, and can be given to a new credential.
  `POST /api/credentials/{name}/rename` with `{"to": "<new name>"}`.
- **How old a key is.** A credential keeps when it was made and when a person last changed its values - typed
  them in, or signed in at the vendor again; a token OpenDuct renews by itself does not count. The Credentials page
  shows it in its *Key* column ("changed 2026-03-02"), and a workflow can read it for every credential, never with a value
  ([the openduct step](#the-openduct-step), `list_credentials`) - to tell a team each week which keys are due a
  change. A credential made before these dates were kept says "age not known, first seen" with the day this
  installation first saw it, never a made-up age. Changing a key is a person's act: OpenDuct does not change a
  vendor's key for you.
- **Personal and shared**: a credential is the workspace's, or a person's own; it can be shared with people and with
  other workspaces, and a run uses it only where that allows - see [credentials](studio/credentials.md).
- **Kept in a store of secrets**: a field may read `secret://<store>/<path>#<key>` - AWS Secrets Manager, HashiCorp
  Vault, Azure Key Vault, Google Secret Manager, 1Password Connect or Infisical - and is read when it is used; see
  [values kept in a store](studio/credentials.md#values-kept-in-a-store-of-secrets).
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
[CI/CD for workflows](cicd.md) for the command line and the ready-made CI. Other programs use the public API: its
requests are described at `/api/openapi.json`, and a token can be limited to parts of it ([the studio's API](api.md)).

- **API tokens** (Settings, its admins): for CI and other programs, each with a name, a role (at most the maker's),
  an expiry (90 days unless said, at most a year) and optionally the workflows it reaches, or the parts of the
  public API it reaches (workflows, runs, credentials' names, variables, folders and tags; each read, or read and
  changed: [the studio's API](api.md)); shown once, kept only as
  its SHA-256, and revoked with a click - within a few seconds on every node of a cluster. A token acts as its maker
  would, limited to its role: a maker who loses the role, or leaves the workspace, takes the token's power with
  them. A token with workflow scopes makes only the CI/CD requests (pull, diff, push, rollback, promote); a token
  never makes tokens, nor signs in at an app's vendor. Each makes at most 120 requests a minute unless its maker
  set another limit, up to 1,000 (*Requests a minute* in the form, `per_minute` in `POST /api/tokens`), counted on
  each node. A request past it is answered `429` with `Retry-After`, and says the limit and how a token with a higher
  one is made; a program that polls - approvals to answer, runs to follow - needs a token made for its pace.
- **Environment** (Settings): the workspace marked as development, test or production, with an order. The switch
  *Changes only by push or promotion* keeps people's edits out: in such a workspace a workflow is added, changed or
  deleted only by a push, a promotion, a rollback or Git (it can still be made live or a draft).
- **Promote** (in the header, only where this workspace is an environment with one after it that you may change):
  choose the target (*To*), **Check**, then **Promote it**. What is saved is copied, not changes not yet saved. The
  target must have every credential, lookup file, data table and other workflow it names; nothing secret is copied.
  A new workflow arrives as a draft.
- **Git** (Settings): the repository, Save to Git, Deploy from Git, the webhook a push to the branch calls and its
  secret (shown once), and what the last deploy did ([Git sync](cicd.md#git-sync)).
- **Versions** shows where each came from: the studio, a push, a promotion, a rollback or Git, and the token.

### The openduct step

A workflow can use the studio's own API with one of these tokens, kept as a credential of kind `openduct`: list the
workspace's workflows or read one, list a workflow's runs or every workflow's (`list_runs`), read a run, read a
workflow's metrics (its last runs by status, their time, the AI tokens they used), start a run, make a workflow live
or a draft (`turn_on`, `turn_off`), and list the workspace's credentials (`list_credentials`). It may do what the token may - a viewer's reads; an editor's also runs and makes workflows live or drafts - and
reaches its own workspace only; its requests are checked, limited and written to the audit log as the token's. The
studio the run is in answers it itself, so a studio on this machine's own address needs no `--allow-private-network`.

A list of runs gives each run's id, workflow, status, error, start (`at`, milliseconds), time, the step that failed,
its `goal` as measured when its workflow has one ([a goal with a number](studio/goals.md)), the AI `tokens` its
steps used and - where the installation has prices for its models - its `cost` ([what a run cost](studio/cost.md)),
with `count` and `tokens` in all; `status` and `since` keep only some. One
workflow's newest 50 runs are read unless `limit` says more (at most 500); every workflow's, the newest 300 in all.
A run's steps come by name only: their results hold the run's data, and come only with `steps: true`. A test run
sends nothing; a preview reads for real and shows a run started or a workflow made live or a draft without doing it.

A workflow read (`get_workflow`) comes with its `definition` - the workflow as its file says it - its `version`, and
when it was made and last changed (`created`, `updated`, seconds since 1970): enough for a workflow to write another's
documentation, or to say what changed between two versions.

A list of credentials (`list_credentials`) gives each one's `name`, `kind` and the names of its `fields` - never a
value - and its times, in seconds since 1970: `created`, `changed` (when a person last gave it its values: typed them in,
or signed in at the vendor again; a run renewing a token does not count), `updated` (the record's last write, a
renewed token included) and `expires` (when a token that nothing renews runs out; null otherwise). A credential
made before these times were kept has `created` and `changed` null and `first_seen` instead - when this studio first
saw it - so its key is known to be at least that old, and is never given a false age.

**Trying a workflow that uses it.** A test run asks the studio nothing: a list comes back empty. Give the step a
`sample` - any JSON shaped like the action's answer - and a test run gives that as the step's result instead, as an
HTTP step's `sample` does; a real run and a preview never use it.

```yaml
- name: keys
  openduct:
    credential: studio
    action: list_credentials
    sample: { credentials: [{ name: crm, kind: hubspot, created: 1768212000, changed: 1772460000 }] }
```

```yaml
# Every 15 minutes: a workflow whose runs today used more than its share of AI tokens is made a draft.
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

`workflow` is a workflow's id - what `list_workflows` gives as `id`, or a formula that works one out. A [workflow
file](cicd.md) may name the workflow by its name instead (`workflow: Notify team`): a push or a promotion puts the
id it has in that workspace in its place, and refuses the file when no workflow there has the name. A name that
reaches a run - a workflow saved in the studio with one - fails the step, saying so.
