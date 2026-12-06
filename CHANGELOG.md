# Changelog

All notable changes to OpenDuct are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-06

### Behaviour changes since 0.1.2

What a workflow, an app or an installation that ran on 0.1.2 does differently on 0.2.0. No workflow or app file is
rewritten, and one that does not say `format: 2` is read as before; these are the differences in what happens when
it runs.

- **Requests to a model are masked by default.** E-mail addresses, phone numbers, card numbers, keys and the other
  values with a recognisable shape are replaced by placeholders before a request leaves, and put back in the answer.
  A model that was sent an address to work on it now sees `[email 1]`. `--model-calls-unmasked` gives the old
  behaviour.
- **An AI step asks its model not to think** before answering, so that `max_tokens` is the answer's:
  `thinking: true` allows it again. An answer that ends at the limit with no text is now an error, not an empty text.
- **Expressions and what is not there.** `has(a.b.c)` is false, not null, when what holds the field is missing;
  `value.x == null` is true for a missing field at any depth, where only a top-level name answered so; `type(x)` of
  what is missing is `null_type`. A record's fields are gone through in the order of their names. `string()` of a
  list is the list as text, where it failed the run.
- **A list or a record in an app action's query** is sent as the service reads it - `ids=1&ids=2`,
  `filters[status]=open` - where it was sent as JSON text. `json.encode` sends the JSON text.
- **An optional secret a credential does not hold** reads as not set, where a real run sent `•••` in its place.
- **An app action's own header** takes the place of its sign-in's header of the same name, where both were sent.
- **In a loop**, a step that did not run for an item no longer shows the item before's answer.
- **The first account of a studio other machines can reach needs a setup token.** A studio that listens on other
  than `127.0.0.1` - the container image's does - writes a one-time token to its output at its start (the line
  that begins `Setup token:`), and the first visit makes the admin's account only with it. Before, whoever reached
  the page first made that account. A studio on `127.0.0.1` asks for none, and one that has an account already is
  not changed ([the studio's own security](docs/security.md#the-studio)).

### Security

- **A setup token for the first account** of a studio that listens beyond `127.0.0.1`: written to OpenDuct's output
  at its start, or given with `--studio-setup-token-file`; a cluster's nodes all write the same one
  ([the first account](docs/security.md#the-first-account)).
- **What a tool was asked and what it answered is masked whatever its fields are called**, in every shape of request
  to a model. A value under a field called `id`, `name`, `data`, `type`, `format` or the like inside a tool's
  arguments or result was passed over where the request carried it as an object - an agent's earlier tool call sent
  again to a service that takes the messages API, among them. A document given to a model as plain text is masked
  too.
- **The Helm chart and the Kubernetes manifest come with a network policy**: only OpenDuct's own pods reach the
  broker's Kafka and replication ports, which those files start without TLS or sign-in
  ([what that leaves open](docs/security.md#the-insecure-setting-in-the-chart-and-the-manifest)).
- **More addresses count as the machine's own network** for `--allow-private-network`: IPv6 addresses that carry a
  private IPv4 one (NAT64, 6to4, IPv4-compatible), Teredo, and the ranges kept for protocols, benchmarks and
  documents. A pipeline's connectors other than its web ones still resolve a name again when they connect
  ([what a workflow may reach](docs/security.md#what-a-workflow-may-reach)).
- **A data folder OpenDuct makes is its owner's alone** (mode 0700). One that is there already is left as it is.
- **The security page has a section for the studio**: what it protects, what must be put in front of it, and what
  the container files' insecure setting means.

### Changed

- **What is between `{{` and `}}` is a formula**, in a workflow or an app that says `format: 2`:
  `Order {{ order }} for {{ customer.name }}`, `{{ Sum(lines, qty * price) }}`, `{{ If(total > 500, "big", "small") }}`.
  More than a hundred functions - text, numbers, dates, lists and tables, encodings
  ([formulas](docs/formula-guide.md)). The text fields of every template and of most apps are written
  so, and so is what the studio and the app generator make. A condition or a list takes one formula in braces too; without
  braces it is an expression, as before. Every template's conditions, lists and values are formulas as well; the
  apps' own conditions are still expressions. The templates' JavaScript steps join text with `+`.
  **No workflow or app file is rewritten**: one that does not say `format: 2` is read as it always was.
  `openduct workflow to-formulas` converts a file, whole or not at all. `string()` of a list, which used to fail a
  run, is now the list written as text.
- The replication log is purged only as far as a snapshot on disk, read back, covers - whatever asks for more.
- A broker removes no partition directory while its copy of the cluster's state is not level with a leader it hears
  from.

### Added

- **Many more apps and templates** than 0.1.2 had: apps for popular services, and templates for common work. Each
  app is a definition written from the vendor's own API
  description or reference - the source and its licence in its README - and tested against recorded exchanges made
  from that documentation; each template is checked and test-run on its own sample.
  Fifteen apps were run against a live test account on 2026-11-16 - some of their actions, none of their
  triggers - and each one's README says what worked: Airtable, Calendly, Gmail, Google Calendar, Google Drive,
  Google Sheets (its sign-in only), HubSpot, Mailchimp, Notion, PayPal, Shopify, Square, Stripe, Typeform and
  WooCommerce. No other app has been run against a live account.
- **Variables**: a workspace's named values, read in every workflow as `{{ vars.name }}` and set on the studio's
  Settings page (`GET` and `PUT /api/variables`). Each is text, a run reads them once as it starts, and each workspace
  has its own, so a development workspace and the production one it promotes to can hold different values under the
  same names ([studio](docs/studio.md#variables)).
- **A guard step, and a guard on an agent's input and answer.** E-mail addresses, phone numbers, card numbers, IBANs,
  IP addresses and secret keys are found by their shapes and masked by kind; words, patterns, links, a JSON shape and
  topics refuse the text. What is found is said by kind and place, never its value
  ([AI steps](docs/ai-steps.md)).
- **AI steps and agents take a run's files, and a fallback model.** Ask AI, classify, sentiment, extract and an agent
  take `files`: pictures, audio, video and PDFs go to the model in the form its service documents, documents and
  spreadsheets as their text. A `fallback` (up to three) is asked when the model fails for its own reasons -
  unreachable, busy, the key or model turned away, or a refusal; the record says which answered and why.
- **Transcribe audio, make a picture, read a text aloud**: `transcribe`, `make_image` and `speak` steps on an AI
  credential, each naming its model; pictures and audio are kept as run files. A service that documents no way to do
  one is refused before anything is sent ([AI steps](docs/ai-steps.md)).
- **Agents: a place to think, every tool of an MCP server, limits as formulas.** `think` among an agent's tools only
  takes its reasoning down; `mcp_server` gives the agent every tool a server offers (`include` or `exclude`, at most
  128); `max_turns`, `max_tool_calls` and `max_total_tokens` may be formulas, worked out as the step starts
  ([AI agents](docs/studio/ai-agents.md)).
- **A memory step, and agents' memory kept in MongoDB.** `memory` reads, adds to or clears the conversation of an
  agent step of the workflow; `store: mongodb` keeps each conversation as one document of a collection.
- **Answers as they are written.** A chat trigger streams an agent's turns; a webhook trigger's `stream` sends an AI
  step's or an agent's words to the caller as server-sent events or as plain text in chunks. Never a guarded answer
  ([chat](docs/studio/chat.md), [triggers](docs/studio/triggers.md)).
- **Webhooks: calls only from listed addresses, failed sign-ins limited, an answer that is a file.** `allow_from`
  lists IPv4 and IPv6 addresses and ranges (anyone else is answered 403; `--trusted-proxy` names the proxies whose
  forwarded address is believed); after 10 failed sign-ins within a minute an address is answered 429 for a cool-off
  that doubles up to an hour. A respond step may answer with a file (`file`, `disposition`), and holds the caller as
  long as `within` says, at most 5 minutes ([triggers](docs/studio/triggers.md)).
- **HTTP step: more sign-ins, pages, batches, a proxy, a pasted cURL command.** Credentials of kind `query`,
  `custom`, `digest`, `oauth2` (client credentials, or a person's sign-in) and `oauth1`; `pages` reads a list page
  after page (100 unless set, at most 1,000) and `batch` pauses between batches; `certificate: unchecked` and
  `proxy` for one step, each said plainly where it is set; and *Paste a cURL command* makes a command the step's
  request, its sign-in left out to be kept as a credential ([HTTP](docs/studio/http.md)).
- **Data steps: JSON Web Tokens, Markdown, compare, only new items, and a workflow's timeout.** `jwt` signs, checks
  or reads a token; `markdown` writes Markdown as HTML and HTML as Markdown; `compare` tells two lists of records
  apart; `only_new` passes the items no earlier run passed, by a key; `timeout: 10m` at the top of a workflow (up to
  3 hours) stops a run that takes longer. `split_text` cuts `by: tokens`, estimated from the words
  ([data steps](docs/studio/data-steps.md), [documents](docs/studio/documents.md)).
- **More file kinds**: `extract_file` reads ODS spreadsheets, Word (DOCX) and RTF documents and ICS calendars;
  `convert` writes XLS, ODS, RTF and ICS. PDF and Word are still not written ([files](docs/studio/files.md)).
- **Formulas: digests, signatures, random text and authenticator codes**: `Hash`, `Md5`, `Hmac`, `RandomText` and
  `Totp` ([formulas](docs/formula-guide.md#digests-signatures-and-codes)).
- **Lower-case formula names, XML and compressed text**: lower-case names such as `format_time`, `parse_time`,
  `regex_replace` and `to_number` give the same answers as the capitalised ones, and `ParseXML`, `XPath`, `ToXML`,
  `Compress` and `Decompress` are there ([formulas](docs/formula-guide.md#the-lower-case-names)). What formulas do not
  have yet is listed on the same page.
- **Requests to a model are masked**: before one leaves, the values in it with a recognisable shape - e-mail addresses,
  phone numbers, cards (Luhn), IBANs (mod 97), IP addresses, national id numbers (US SSN, Brazilian CPF, Indian
  Aadhaar, Spanish DNI and NIE, each by its own check), keys and tokens by their services' shapes, private keys, JSON
  web tokens, bearer and basic credentials, passwords in links and beside their names - are replaced by numbered
  placeholders (`[email 1]`, `[secret 2]`), the same value always the same one, and put back in the answer, in a
  chat's streamed answer and in the arguments of the tools an agent calls. Every AI step, agent turn (what its tools
  gave back among it), chat, retrieval (embeddings and reranking too), computer use, picture and speech.
  The values are held in memory for one call, never logged or kept; a step's record counts what was masked by kind
  (`masked: {email: 1}`). On by default; `openduct start --model-calls-unmasked` (or `OPENDUCT_MODEL_CALLS_UNMASKED`)
  turns it off for an installation whose models are its own. Names, postal addresses, free text and the contents
  of files (a picture, a recording, a PDF) are not recognised and go as they are: keep those out of what a step
  sends, or send them only to a model of your own. A guard step finds national id numbers, bearer and basic
  credentials and passwords too (`national_id`), and takes a phone number only after a `+` or with spaces, dashes,
  dots or brackets between its groups: a bare run of digits, a date and time, an id that starts with a year, an amount
  or an order's `#1001` is left alone.
- **Perplexity app**: answers from the web with numbered sources, at an effort level or on a named model, with the
  tokens and cost of each answer (Perplexity's Agent API, which took the place of its Sonar chat completions), and
  ranked search results (its Search API).
- **Stack Exchange app**: questions of Stack Overflow and the other Stack Exchange sites searched - by words, tags,
  time, answered or not - and read with their answers; with no key, or an app key from Stack Apps for its own daily
  allowance. **GitHub**: discussions searched (`search_discussions`, through the GraphQL API).
- **A template that finds people asking for help with what you do**: each morning, the last day's posts on Hacker
  News, Stack Exchange and GitHub issues and discussions (Reddit once Reddit agrees to the use) that describe a
  problem you solve; only titles and texts go to a model, the author's name, handles, links and e-mail addresses
  masked first; it scores each post and drafts a reply for a person to read, rewrite and post by hand, under
  each forum's own rules; one digest by e-mail or Slack, nothing posted, no post sent twice.
- **The openduct step**: a workflow uses the studio's own API with an API token of its workspace - lists the
  workflows, reads a workflow's runs (or every workflow's: each run's status, error, start, time and the AI tokens
  its steps used, its data only when asked for) and metrics, starts a run, turns a workflow on or off - as the
  token's role allows, its requests checked, limited and in the audit log as the token's. The studio answers it
  itself, so a studio on this machine's own address needs no `--allow-private-network`. A test run shows the request
  and stands in with empty lists; a preview reads for real and only shows a change. `GET
  /api/workflows/<id>/runs?limit=` reads up to 500 runs.
- **Approvals say who answered** (`answered_by`: the person signed in to the studio who pressed the button), and
  may name the only people who may answer them (`approvers`: e-mail addresses, or a formula giving them) - anyone
  else, an AI agent that saw the link among them, is refused and the run keeps waiting.
- **`list.flatten()`** in expressions: a list's lists' items in their place, one level deep.
- **Perplexity**: research in the background for questions that take longer (start, check, stop), and every source
  of an answer.
- **Templates for running AI agents safely** (6): every agent's sensitive action waits for a click in Slack; one audit
  log of what every agent does, secrets and personal data masked; spend and errors watched every 15 minutes with a
  switch that turns a runaway agent off; a morning security briefing from cited research and the agents' numbers;
  a security checklist for onboarding a new AI platform, researched and approved; an AI workflow of the workspace's
  own turned off when its AI tokens today or its failures in the last hour run away (the openduct step). Agents sign
  in with their own identity (a JWT from the company's identity provider) and share a registry and an audit table.
- **What a workflow's runs keep, and one workflow for the failures of many** ([runs](docs/studio/runs.md)):
  `on_failure` names the workflow a workflow's failed runs go to - one whose trigger is *When one fails*
  (`trigger: failed`), given the failed run's record, the step it failed at and its error; a chain stops after 3. A
  `run_data` step saves a few named values with the run, and the Runs page and `GET /api/workflows/<id>/runs` find
  runs by them and by how they ended (`?data.order=A-1&status=failed`). `keep_runs` in a workflow, and
  `openduct start --keep-runs` for the installation, say how long runs are kept (1 hour to 366 days), how many (the
  newest 10 to 1,000,000), and whether successful, failed and by-hand runs are kept whole or only as their steps;
  chat and tool workflows keep their answers. `hide_values` shows a workflow's runs without their values, and
  `time_saved` says how long a run saves a person, totalled on the dashboard.
- **Keep nothing**: one switch for the whole installation, `none` or `all` - `openduct start --keep-values`, or the
  installation admin's `GET`/`PUT /api/installation/keeping` while it runs, audited and taken up by every node within
  seconds. Keeping nothing, a run's history is its outline (its times, how it ended, each step's name, kind, tries
  and time, an error's kind and status code - never its words); a failed record goes to the `on_failure` workflow
  and is set aside nowhere; data tables, a workflow's state, an agent's memory kept by OpenDuct and `only_new` are
  refused when a workflow is saved, checked or turned on; a chat's turns and a caller's answer are held in memory,
  and a run that waits is sealed, only for as long as they are needed; the events and topics runs are done with are
  taken from the disk. Turning keeping off deletes what was kept, once confirmed (`delete_kept: true`). Every page of
  the studio says which it is ([Keep nothing](docs/studio/keep-nothing.md)).
  A new installation keeps run data and tables; its admin can turn keeping off.
- **Holding runs, usage and activity: the installation's own API** ([installation](docs/studio/installation.md)), for
  whoever runs the installation - a person, or a script that upgrades it - with the token in
  `--installation-token-file` or the installation admin's session, each change in the audit log. It limits nothing
  and sends nothing anywhere: a hold is only ever asked for, and the counts are only read. `POST /api/installation/hold` holds new runs: webhooks, forms, chat
  messages, app events and the Run button are still taken and kept, a schedule's times are skipped and written in the
  history as `held`, polls wait and runs going finish; released, what was kept runs in the order it came. The hold
  outlives a restart, and every page of the studio shows it. `GET /api/installation/usage` gives runs by how they
  ended, AI calls and tokens, and bytes in and out, for each day and each workspace - counts only, added up from the runs'
  histories and kept 400 days. `GET /api/installation/activity` says whether the installation is busy: the runs and
  polls going, the last run's times, what is kept to run.
- **Asking in a messenger, and the chat during a run.** A form or an approval with `via` asks in Slack, Microsoft
  Teams, Telegram, Discord, Google Chat, WhatsApp or e-mail, with buttons that open its page; opening a link never
  answers ([forms](docs/studio/forms.md)). A chat's run can tell the person something at once
  (`chat_message: {say}`), ask and wait for their next message (`chat_message: {ask}`), and take the files sent with
  a message (`uploads`: up to 10 MB each, 10 at most) ([chat](docs/studio/chat.md#during-a-run-saying-asking-files)).
- **Code steps on the machine's own Python and Node.js, with any package.** A `python` or `javascript` step with
  `runtime: python` or `runtime: node` runs on the installation's Python 3.9+ or Node.js 18+ (found on the PATH, or
  named with `--python-interpreter` and `--node-interpreter`) and may use any PyPI or npm package it names at an
  exact version (`packages: [requests==2.32.3]`, `["dayjs@1.11.13"]`). The packages are installed when the workflow
  is saved - never during a run - into a venv or a `node_modules` of their own, and locked with each file's hash:
  installing again (another node, a new machine) installs exactly those files or refuses. `openduct packages
  install|list|forget` does the same from the command line; `--python-index` and `--npm-registry` name another
  source. Each run is a process of its own with JSON in and out, a time limit (30 s unless set, up to 10 minutes), a
  memory limit, the network, and a clean environment with no OpenDuct variable, key or token; on Linux it reads
  only the system, its packages and its own working folder, and writes only that folder (Landlock), so OpenDuct's
  data folder, keys, tokens and credentials are out of its reach. Where a step cannot be confined (macOS, Windows,
  Linux without Landlock, Docker Desktop) it does not run unless the admin starts OpenDuct with
  `--allow-unconfined-code-steps`, which the start, the log and the step's editor then warn of; an installation
  started with `--installation-token-file` refuses that setting. A test run gives the step's `sample`
  instead of running it. The step's editor shows the Python and Node.js versions found (or what to install), the packages with
  add and remove, and whether they are installed, being installed, or why not. The container image now carries
  Python 3 with venv and Node.js with npm (about 180 MB more); each release also publishes `<version>-slim` and
  `latest-slim` without them. Built-in JavaScript and Python steps are unchanged
  ([code steps](docs/studio/code-steps.md)).

- **SQL values by name**: `WHERE email = :email` with `params: { email: '{{ value.email }}' }`, the same in a
  `postgres`, `mysql` or `sqlserver` step, and in each of several statements. A name may be used more than once.
  Each name becomes the database's own place for a value before the step runs, so values still go beside the SQL,
  never into it; a `:name` in a string, a quoted name or a comment is left alone, and so is PostgreSQL's `::type`. A
  name without a value, or a value the SQL never uses, is refused when the workflow is read. A list of values for
  `?`, `$1` or `@p1` works as before. The studio writes new SQL steps with names, and shows a name beside each value.

- **Commands: a program on the OpenDuct machine, and a command on another server over SSH.** A `command` step runs
  a program on the machine OpenDuct runs on - off unless the installation's admin starts it with `--allow-commands`,
  and then only the programs the admin names (`--command df=/bin/df`); a step names a program by that name, never by
  a path. The program is started directly, its arguments a list: no shell reads them, so a value cannot become a
  command line. A `script` (sh, bash, PowerShell) runs only through a shell the admin names (`--script-shell
  sh=/bin/sh`) and takes no `{{ }}`: values reach it as arguments or named variables. Each run has a clean
  environment (only the variables the step names; a credential's field by `secrets`), a working folder (an empty one
  of its own, or one inside a `--files-root` folder), a time (30s, at most 10m), a size its outputs are kept to, and -
  on Linux - a memory limit; what it started ends with it. An `ssh` step runs a command or a script on another server
  with OpenDuct's own SSH client (the one SFTP uses): a new `ssh` credential (or an `sftp` one), the server's host
  key required - the credential's, or the first one seen only with `--ssh-trust-first-use` - every argument quoted
  whole for the server's shell, and this machine's own network refused unless allowed. Both give `exit_code`,
  `stdout` and `stderr`; a test run and a preview run nothing (a `sample` stands in); every run is written to the
  log. As an agent's tool, each call waits for a person to approve it in the studio (`--agent-commands-unapproved`
  turns that off). Tested with real child processes and against OpenSSH's `sshd` on the test machine; not yet run
  against Windows servers or PowerShell. Two templates.

- **A browser step, and `browse` for agents.** For the sites that have no API: a `browser` step opens a page in a
  real Chrome or Chromium and acts on it as a person would - type (a stored secret by its credential's field), click
  (by a CSS selector or by what the element says), choose, press a key, scroll, wait for something, read elements,
  the page's text and its form's fields, take a picture, print a PDF, and fetch a file signed in as the page is -
  with OpenDuct's own DevTools client (no new dependency). OpenDuct starts no browser: the installation's admin runs
  one and gives its address (`--browser ws://127.0.0.1:9222`). Each step gets a browser profile of its own, thrown
  away after it. Every request a page makes is held until OpenDuct lets it go: http and https only, and - unless
  `--allow-private-network` - no private address, by the name's look-up here and by where the browser says a page's
  answer came from. A time (60s, at most 10m), a count of pages, and sizes bound each step; a test run and a preview
  open nothing. An agent's `browse` tool shows the model the page as text with numbered elements and acts by
  number, one session for the agent's step, with a count of actions, an optional list of hosts, secrets typed by
  name without the model reading them, and - when asked (`approve: submit` or `all`) - a person's approval in the
  studio first. Tested against a headless Chrome on the test machine and against a stand-in of the DevTools address;
  not yet run against a browser in a container or a hosted browser service. Cookies are not kept between runs.
  Two templates.

- **Computer use.** A `computer` step lets a model work a whole desktop from pictures of it -
  look, click, double-click, type, press keys, scroll, drag, wait - until a task is done: for the programs that have
  neither an API nor a web page. The desktop is never the machine OpenDuct runs on: the installation's admin runs
  one for it (a Linux desktop in a container, a Windows VM with a VNC server) and names it (`--desktop
  office=10.0.0.12:5900`); a step names a desktop by that name and reaches no other. It is seen and worked over VNC
  with OpenDuct's own RFB client (versions 3.3 to 3.8, no sign-in or VNC's password check, raw pixels; no new
  dependency), a large desktop shown to the model smaller and its places turned back. The model is any whose
  provider offers computer use, asked in the provider's own form: Anthropic's computer toolset
  (`computer_toolset_20260801`) and its earlier computer tools, and OpenAI's Responses API. A step has a count of
  actions, a time and tokens; every action is in its record with the picture after it kept as the run's files;
  the studio lists the sessions that run, each with a Stop button; `approve: all` has a person approve each action
  first, and a check the model's provider wants acknowledged always waits for one. One run at a time works a
  desktop. A new `vnc` credential holds a desktop's password. Tested against a stand-in VNC server and model
  answers written from the providers' API descriptions; not yet run against a real VNC server or a live model. VNC
  is not encrypted: the desktop belongs on a trusted network or behind a tunnel. One template.

- **An audit log.** Every change in a workspace is written down with who made it (a person, or an API token and
  whose it is), what it was, to what, when, from which address and how it was answered - a refused attempt too,
  never a secret. A workspace's admins read it on the Audit log page, search it and save it as CSV, or read it with
  `GET /api/audit`; sign-ins are the installation's admin's. Entries are kept on the broker for 400 days and no
  request edits or removes one ([studio](docs/studio/audit-log.md)).

- **Each run as an OpenTelemetry trace.** A span for the run and one for each step (a loop's steps under the loop),
  kept on disk as OTLP JSON Lines in the log directory's `traces` folder. A run started by a request with a W3C
  `traceparent` goes on in the caller's trace; an HTTP step hands the trace on to the service it calls. Spans hold
  names, times and counts, never a step's data. A run in the studio shows its trace's id
  ([deployment](docs/observability.md#traces)).

- **Lineage in the OpenLineage format.** Each workflow run is kept as two events - its start and how it ended -
  naming the workflow, the run, and the topics and data tables it read and wrote, in the log directory's `lineage`
  folder. Not yet the tables a SQL step touches, files, or pipelines ([deployment](docs/observability.md#lineage)).

- **Templates of whole business processes**: unpaid orders into a workbook every Monday, form answers
  into a CRM, payments matched to the books, overdue invoices chased once, refunds, time off and access requests that
  wait for an approval, a supplier's price list, pump telemetry to work orders, change capture into BigQuery, a
  mainframe's fixed-width extract with packed decimals. Each is checked and test-run on its own sample; a test answers
  an app with its recorded example and reads no files, so four of them stop early there (nothing new to work on), and
  their later steps were tried on made-up data. No template has been run against a live account.

- **A PDF read page by page, and its tables as tables.** `extract_file` with `by_page: true` gives each page's text
  as `page_texts` beside the whole text, so a passage can say which page it is on. With `columns: true`, a table's
  cells are a tab apart where the text leaves a column's gap between them - the gap measured with the font's own
  glyph widths when it gives them - so a workflow can read a table's rows and keep each figure with its column's
  name. Tried on tables written by the Mac's PDF writer, tight and loose, and on justified text (no tabs).

- **One Qdrant credential for the vector store and the Qdrant app.** An app may sign in with a credential kind
  OpenDuct's own steps use - only with the same fields - and the kind is listed once. The new Qdrant app (collections
  listed, looked up and removed; every point read; aliases moved) signs in so: a workflow that rebuilds a collection
  with a new embedding model uses the credential its searches use.

- **An app that answers "too many requests" is asked again.** A request an app answers 429 - such as a page of a
  long list read faster than the vendor allows - is sent again after the wait the app gives (`Retry-After`, in
  seconds), or else after 5, 15 and 40 seconds, up to three times and never more than a minute at once; then the
  vendor's own words fail the step, as before. A recorded exchange of an app shows the same request again after a 429.

- **Apps sign in to AWS** (app kit): `aws:` in a sign-in signs each request with AWS Signature Version 4 - an access
  key, its secret and a session token for temporary keys, for the service and region it names - with the S3
  storage step's signing code, checked against AWS's signature test suite. A recording's `at:` fixes the time its
  requests are signed at ([apps](docs/apps.md#signing-in-to-aws)).

- **More ways an app signs its webhooks** (app kit): HMAC-MD5 (Patreon), an HMAC of the body written as Base64
  (`{body_base64}`: Follow Up Boss), and a plain SHA-1 or SHA-256 digest of what is signed with the secret in it
  (`{secret}`: Cloudinary's body, time and API secret) ([apps](docs/apps.md#a-webhook)).

- **An app's XML answers are read into records** (app kit): an answer typed `application/xml` or `text/xml`, or any
  answer of an action that says `response: xml`, is read so `result`, `items`, `error` and `output` work on it as on
  JSON - elements and attributes as fields, a repeated element as a list, text as `text` - for XML-only services
  such as BigBlueButton; `response: text` keeps it as text ([apps](docs/apps.md#the-definition)).

- **A sign-in at the vendor may give the vendor a `redirect_uri` of its own** (app kit): eBay is sent its RuName,
  the name its developer pages registered the callback address under, in place of the address - from the install's
  registration (`redirect_uri: "{{ credential.runame }}"`) ([apps](docs/apps.md#signing-in-with-oauth-20)).

- **An app's action may name any HTTP method the service takes** (app kit): WebDAV's PROPFIND, MKCOL, MOVE and COPY
  for Nextcloud's files, besides GET, POST, PUT, PATCH and DELETE; CONNECT and TRACE are refused. A method other
  than POST, PUT and PATCH sends no body unless `send` writes one ([apps](docs/apps.md#the-definition)).

- **A JSON body keeps a field the service requires even when it comes empty** (app kit): `keep_empty: [inputs]`
  sends `inputs: {}` when the step gives none or an empty one, as Dify's chat requires
  ([apps](docs/apps.md#the-definition)).

- **An install's registration with a vendor may hold more than its client** (app kit): `oauth2: {registration:
  [...]}` names what else the admin enters under Settings → App sign-ins, and the sign-in sends it on every call.
  Google Ads' developer token is kept so, and is no longer something each step must give
  ([apps](docs/apps.md#signing-in-with-oauth-20)).
- **An app's action waits on a job** (app kit): a request under `then:` with `until:` is asked again every `every`
  seconds, at most `tries` times and ten minutes in all, until its result says the work is done
  ([apps](docs/apps.md#the-definition)).
- **A key in the body, and a signature over the query** (app kit): a sign-in's `body:` adds its fields to each
  request's JSON or form body; `sign: {over: query, key, header}` puts the HMAC-SHA256 of the request's query, as
  it is sent, in a header ([apps](docs/apps.md#the-definition)).
- **An app with no sign-in** (app kit): a definition may leave `sign_in` out, and a step of such an app names no
  credential. Hacker News is used so ([apps](docs/apps.md#the-definition)).
- **One app on several hosts** (app kit): an action may have a `base_url` of its own - another of the app's
  `hosts` - in place of the app's ([apps](docs/apps.md#the-definition)).
- **A list's next page as a path, and a cursor in the body** (app kit): `next` may give a path (`/v2/orders?cursor=b`),
  asked of the server the list was asked of; `page_in: body` now puts a next page's values in a form body as well as
  a JSON one ([apps](docs/apps.md#the-definition)).
- **`uuid()` in expressions as in formulas**, and **an empty record an app's request means to send** (app kit):
  `uuid()` gives a new version 4 identifier each time ([expressions](docs/expressions.md#encoding)); a record written
  `{}` in an action's `send` is sent as `{}` rather than left out with the fields that came empty
  ([apps](docs/apps.md#the-definition)).
- **A token request as JSON** (app kit): `oauth2: {token_body: json}`, for a vendor whose token address takes no
  form. Raindrop.io gains **Sign in with Raindrop.io** ([apps](docs/apps.md#signing-in-with-oauth-20)).
- **An app signs in with a name and a password for a token** (app kit): `login:` in a sign-in says where the token
  is asked for and where the answer has it; it is kept as an OAuth token is and asked for again as it runs out, or
  when the service takes it no more. The address may be a server of one's own, checked as a token address is. Zoom
  gains its Server-to-Server OAuth sign-in ([apps](docs/apps.md#a-token-for-a-name-and-a-password)).
- **An OAuth sign-in keeps what its token answer says beside the token** (app kit): `oauth2: {keep: {field:
  expression}}`, on connecting and on each renewal, and a `base_url` may begin with such a field - checked, as each
  request is made, to be https and one of the app's hosts. Salesforce reads its org's address from the token
  answer, with no request of its own for it ([apps](docs/apps.md#signing-in-with-oauth-20)).
- **Files in an app's requests** (app kit): `body: multipart` sends a form whose parts are text and a run's files,
  with their names and types, and a `body: raw` file now counts against the run's own limits. Box's **Download
  file** gives the file, with `response: file` ([apps](docs/apps.md#the-definition)).
- **An app signs its own tokens** (app kit): `jwt:` in a sign-in makes a short-lived signed token (HS256 with a
  secret written as text, hex or Base64; RS256 and ES256 with a PEM private key) from the credential as each
  request is built, read as `credential.jwt`; with `oauth2: {grant: jwt_bearer}` the token is traded for an access
  token, as a Google service account's is. Ghost gains its Admin API sign-in and **Create a post**
  ([apps](docs/apps.md#a-token-the-app-signs-itself)).
- **An app signs a person in at a service of the customer's own** (app kit): an OAuth sign-in's `authorize` and
  `token` addresses may name the credential's fields - an instance's name, a self-hosted server's address - and
  the client may be the credential's own (`client_id`, `client_secret` fields) in place of the install's
  registration. The fields are typed in before Connect; each address is checked, as it is used, to be https and
  one of the app's hosts or the address the credential gives. ServiceNow gains **Sign in at the instance**
  ([apps](docs/apps.md#signing-in-with-oauth-20)).
- **Expressions answer for what is not there, and go through a record in order.** `has(a.b.c)` is false, not null,
  when what holds the field is missing; `type(x)` is `null_type` for what is missing; and `a.lines[9] == null` is
  true for a list shorter than that, as `a.b.c == null` is for a field. Everywhere else a missing field still makes
  the answer null. A record's fields are
  gone through in the order of their names (`record.map(k, ...)` gave a different order from run to run), and
  `keys(record)` and `values(record)` give them so. `'%05d'.format([n])` fills with zeros (a width before any
  clause; spaces without the leading zero), and `text.padStart(width, fill)` and `padEnd` make a text a width. A
  `wait`'s `until` takes a time an expression works out (`timestamp(value.due)`), as well as text and milliseconds.
- **More ways an app's deliveries are checked** (app kit): HMAC-SHA512 and a secret given in hexadecimal
  (`key_encoding: hex`); another header's value in what is signed (`{header:<name>}`); signatures made with the
  app's own key - ECDSA on P-256 and RSA (SHA-256, and SHA-1 where an app still uses it) - checked with the public
  key the credential holds, PEM or Base64; a signed token (`jwt_hs256`: signature, algorithm, `exp` and `nbf`); and
  a signature the body itself carries (`signature_field`, `{field:<expression>}`). Tested with deliveries signed in
  the tests (keys made there, the repository's stand-in RSA key, one SHA-1 signature made with OpenSSL); no app
  uses them yet, and none has been checked against a vendor's real deliveries.

- **A value of the delivery's query in what a webhook signature covers** (`{query.<name>}`), beside header values:
  Mercado Pago signs the id in the address, a request id header and a time ([apps](docs/apps.md#a-webhook)).
- **A webhook signature's names and values may have a semicolon or a space between them** (`separator`), as
  Paddle's `ts=...;h1=...` has; a comma remains the default ([apps](docs/apps.md#a-webhook)).
- **More of the signatures apps put on their webhooks can be checked** by an app's trigger: another header's value
  and a form's fields in what is signed (`{header.<name>}`, `{form}`), a secret written as hex or Base64 used as the
  bytes it stands for (`secret_encoding`, `secret_prefix`), and several signatures in one header, one of which must
  match (`separator`) - Standard Webhooks, Close, Mandrill and Twilio ([apps](docs/apps.md#a-webhook)).
- **Lists and records in an app action's query**: a list is sent once for each value (`ids=1&ids=2`, or
  `ids[]=1&ids[]=2` under a name written with brackets), and a record field by field with its names in brackets
  (`filters[status][$eq]=open`), so a parameter's name can come from an input. Until now both were sent as JSON
  text; `json.encode` sends that where a service wants it ([apps](docs/apps.md#the-definition)).
- **Expressions: `md5(text)`, `json.encode(value)`, `url.encode(text)` and `merge(a, b)`**, for what a service's API
  asks of a value - Mailchimp's subscriber hash, a parameter that carries JSON, a name in an address, two records
  sent as one ([expressions](docs/expressions.md#encoding)).
- **An `http` step signs in with an app's credential**, for a request the app has no action for: the app's own
  sign-in is added (OAuth tokens renewed), and the credential goes only to the app's hosts
  ([apps](docs/apps.md#a-request-the-app-has-no-action-for)).
- **What to look at before a workflow goes live.** `openduct workflow check` now also says, in a sentence each,
  the things that work in a test and hurt afterwards: nothing set for when a step that reaches outside fails (no
  `retry`, no `on_error: continue`), a webhook anyone who knows its address can start (no `token`), a key or a token
  written into a step where a credential belongs (named by its step and its kind, never shown), a workflow of more
  than 30 steps, and four or more steps in a row that only shape data. These are reminders: the workflow is still
  ready, and `--strict` makes them a failure for a pipeline that lets none through.
- **Among the apps**: CRMs and sales (Salesforce, Pipedrive, Zoho CRM, HighLevel, Keap, ActiveCampaign,
  Agile CRM, Hunter), support (Freshdesk, Zammad, Help Scout, ServiceNow, PagerDuty), marketing and email (SendGrid,
  Brevo, Mailjet, Mailgun, MailerLite, lemlist, Mautic), work and projects (Asana, ClickUp, monday.com, Trello,
  Linear, Todoist, Coda, Baserow, NocoDB), files (Dropbox, Nextcloud), Google (Analytics, Ads, BigQuery, Contacts,
  Slides, Tasks, Translate, Books, Business Profile, Firestore, Workspace Admin) and Microsoft 365 (SharePoint, To Do,
  Entra ID), messengers (Matrix, Mattermost, Rocket.Chat, Gotify, Pushover) and more. Each is written from the
  vendor's own API description or reference - the source and its licence in its README - and tested against
  recorded exchanges made from that documentation. Each app's README says whether it has been run against a live
  account.

- **Vector databases, and stores for agents' memory.** `vector_store` and `ask_documents` keep and find pieces on
  Qdrant, Weaviate, Milvus (and Zilliz Cloud), Chroma, Pinecone, Redis's vector search and MongoDB Atlas Vector
  Search, as they do on PostgreSQL with pgvector - the store named by `store`, or chosen by the credential's kind; the
  same add (a document added again losing its old pieces), search (top-k, least score, metadata filters, rerank) and
  delete by document; the same output, bounds, and test and preview rules. `create: true` makes the collection on
  first use, its width taken from the first vectors. A metadata filter is written once and sent in each store's own
  language (Qdrant's `must`, Weaviate's `where`, a Milvus expression with its values apart, Chroma's `where`,
  Pinecone's filter, Redis tags, a `$vectorSearch` filter); one a store cannot express is refused when the workflow is
  read. The web stores go through the run's HTTP requests and Redis and MongoDB over the storage steps' connections,
  this machine's network refused unless allowed. New credential kinds: `qdrant`, `weaviate`, `milvus`, `chroma`,
  `pinecone`, `mongodb`. `store: memory` keeps pieces for one run only, for small sets and tests. An agent's `memory`
  may name a store - `postgres` (a table it makes when asked), `redis` (keys with a TTL) or `table` (a data table the
  studio offers to make) - with the broker's window, clear and forget-after rules and its per-workspace keys; the
  broker stays the default. The studio's vector store step has a *Kept in* picker, the credentials page the new
  kinds' forms, and the agent's memory where it is kept. Tested against stand-ins of each store's API, not live
  accounts.

- **Test runs answer like the real thing, and use a stand-in for a table not made yet.** A test run answers an app's
  action with the app's own example answer - the result of its recorded exchanges - and an HTTP step with the sample
  answer it is given (`sample:`), so a list step, a loop or an expression over the items after it goes through them
  as in a real run; each such step is marked "sample answer, nothing sent", with the request it would have sent
  beside it. An app with no recording of the action, an HTTP step without a sample, and a preview are as before. A
  table not made yet is an empty stand-in in a test run, with the columns the step gives it, and its step says so; a
  real run still fails there, plainly.

- **SQL databases.** A `mysql` step (MySQL and MariaDB) and a `sqlserver` step (SQL Server 2012 and later, Azure SQL),
  each with a client of OpenDuct's own: values from expressions sent as parameters of their own types (`?`, `@p1`),
  never written into the SQL; rows read in their columns' types (numbers and decimals exact, dates and times as the
  database reads them back, JSON as JSON, binary as hex); several `statements` in one `transaction`; `read_only`,
  checked when the workflow is read and run where the database keeps it from writing - for an agent's tools; limits
  on rows (`max_rows`), time (`timeout`) and bytes. The `postgres` step takes the same settings; without them it reads
  and runs as before. A trigger of a table's new or changed rows (`trigger: {mysql|sqlserver|postgres: {table,
  cursor, key, where, every}}`), polled as app triggers are: once across a cluster, through restarts, from when it is
  turned on. Credentials of kinds `mysql` and `sqlserver`, sealed: host, port, database, user, password, and TLS
  checked against the system's roots, a CA, or the server's own certificate. Test runs send nothing; previews run
  what only reads. The builder has both steps and *A database* among the triggers. A template: *New paid orders in
  MySQL, added to a Google Sheet*. SQLite is not in it yet.
- **The app generator** (app generator). `openduct app from-openapi <file or address> --name <app>` makes an app's
  folder from a vendor's OpenAPI 3.0/3.1 or Swagger 2.0 description, JSON or YAML (bounded in size, depth and values;
  an address fetched through the private-address rule of the HTTP step): its hosts from the servers; its sign-ins
  from the security schemes (API key in a header, the query or a cookie, bearer, basic, OAuth 2.0 authorization code
  and client credentials); up to `--actions N` actions (25 by default), the main resources' list, look-up, create,
  change and remove first, each with inputs named plainly, an output and its pages (Link header, next address,
  cursor, last id, page number, offset); a README with the vendor's docs and how to register an OAuth app; and a
  recorded test for each action and a refusal, from the description's schemas, that `openduct app test` passes with
  no account. What it cannot take is listed under Not done. `openduct app from-mcp <address> --name <app>` makes an
  app whose actions call a vendor's MCP server's tools: an action may now name `mcp: <tool>` instead of a request,
  run through the MCP client, and be recorded with `call:` and `answer:`. An action may say what it gives
  (`output:`). `openduct app check` reports each app's quality - actions described, with an output and recorded,
  sign-ins, hosts - as a score; `--bar 80` fails one below the bar apps ship at. Four apps made with it from their
  vendors' own descriptions, fetched 2026-11-27: Box, Resend, Intercom and Klaviyo; and a template, *Welcome a new
  sign-up by e-mail with Resend*.

- **Custom apps** (app generator): the studio's Apps page adds a workspace's own app - from an API description's
  address or file, an MCP server's address, or an app.yaml - showing the actions proposed (to untick), the sign-ins
  and the quality report before it is saved; changes, exports and removes them. A custom app is kept on the log
  (`__openduct.model.custom-apps`), the same on every node, offered and read only in its workspace's workflows, with
  credential kinds of its own no other workspace may use. Editors and admins change them; viewers see them. API:
  `/api/apps/custom`.

- **Storage**: files in folders and on servers, read into a run's files and written from them. One *storage* step
  lists, reads, writes, moves, copies and deletes files and makes folders - in a folder of this machine the
  installation allows (`--files-root name=path`, several allowed), on an SFTP server, an FTP server (FTPS by
  default), or in S3 and the stores that speak its API (MinIO, Cloudflare R2, Wasabi, Backblaze B2; with S3's
  presigned addresses) - its credential saying which. Paths are checked before anything is reached: `..`, absolute
  paths and links that lead out of a folder are refused; servers on this machine's own network need
  `--allow-private-network`. SFTP runs on an SSH client of OpenDuct's own (ring only), the server's key pinned or
  kept the first time and then required; an FTP server's passive answer cannot send OpenDuct to another address.
  The *compress* step packs and unpacks ZIP, gzip, tar and tar.gz, bounded against archives that unpack to far
  more than they hold. The *redis* step gets and sets values (with a time to live, or only when missing), counts,
  pushes to and pops from lists, and publishes. Triggers: new (or changed) files in a folder, polled once across a
  cluster and through restarts; a Redis channel's messages, listened to by one node. S3 requests are signed by the
  same code as the S3 sink (`openduct_connect::sigv4`, checked against AWS's own examples). Test runs reach
  nothing; previews read and show writes; each step is an agent's tool. The builder has the steps, triggers and
  their credentials; a template reads a partner's new CSV files over SFTP into a data table.
- **Web pages**: a *web* step for what people mean by "fetch this page" and "scrape this site", in OpenDuct's own
  code (a page's markup built into a tree as a browser builds it, CSS selectors, the part a person reads found and
  written out). `fetch` gives a page's readable text as Markdown or plain text - in reading order, headings, lists,
  quotes, code and tables kept, navigation, sidebars, banners, cookie notices, comments and footers left out - with
  its title, description, language, canonical address, links and pictures at their full addresses, and its HTML as
  text or a run's file when asked. `select` picks fields out by CSS selectors (text, an attribute, Markdown or HTML;
  one or all; records of fields inside each element). `crawl` reads a site outward from an address - the same site
  or addresses matching patterns, to a depth, a number of pages and a time - honouring robots.txt (it can be turned
  off) and its Crawl-delay, one host at a polite rate, from its sitemap too when asked. `sitemap` lists a site's
  sitemap or sitemap index, gzipped ones too; `feed` reads RSS, Atom and JSON feeds. A page the run already has
  (`from`) is read without fetching. Limits on bytes, time, redirects, pages, items and a selector's matching; every
  address and redirect checked against this machine's own network; requests name OpenDuct as their User-Agent
  unless the step names another; pages in other character sets (through `encoding_rs`, already in the build) and
  gzip read. A test run fetches nothing and reads a sample page in its place; a preview fetches for real; as an
  agent's tool the model gives the address. A *feed* trigger runs a workflow for each new item, polled once across a
  cluster and through restarts, an unchanged feed answering with nothing. The builder has the step and the trigger;
  templates crawl a documentation site into a table and send a blog's new posts to Slack.
- **More places for the storage step**: Azure Blob Storage, Google Cloud Storage, Dropbox, Box, OneDrive and
  SharePoint document libraries, and Google Drive, as credential kinds of the same step - every action (list, read,
  write, move, copy, delete, make a folder; presign on Azure and Google Cloud Storage), the same path checks,
  limits, test and preview rules, each over the vendor's own API through the run's HTTP effects (the guard against
  this machine's own network holds). Azure signs each request with the account's Shared Key (a signer of its own, its
  string-to-sign checked against Microsoft's examples) or carries a SAS token, and works with Azurite; Google Cloud Storage trades a
  service account's key file for a token with a JWT signed RS256 on `ring`, and signs V4 addresses. Dropbox, Box,
  OneDrive and Google Drive are connected with the studio's Connect (a new Dropbox app carries the sign-in; the
  Microsoft 365 sign-in asks for `Files.ReadWrite.All` too, for SharePoint sites), their tokens refreshed and kept;
  Box also takes a developer token. Box, OneDrive and Google Drive find files by walking a path's names to ids, from
  a `folder_id` or the top; OneDrive takes a `drive` (`me`, a drive's id, `site:<id>`); a Google Doc is exported when
  read (`export: office`, `pdf`, `text`, `open`). The new-files trigger reads Dropbox's cursor, Graph's delta and
  Drive's changes instead of listing the folder each time, and lists Azure, Google Cloud Storage and Box - once
  across a cluster and through restarts, as before. The builder offers the credentials and each place's settings; a
  template keeps new Dropbox invoices in Azure Blob Storage.
- Forms and runs that wait. A form trigger: a page the studio serves for the workflow (text, long text, number,
  e-mail, date, dropdown, checkbox and file fields, each with help, whether it must be filled in and its limits),
  checked in the browser and again on the server, with a thank-you page or an address to go on to, a page token, an
  optional password and a limit of answers per minute from one address; each answer is a run. Steps that wait: *Ask
  with a form*, *Ask for approval* (approve or reject, with a comment), and *Wait* for a call to a one-time address,
  until a time, or for longer than an hour. A run that waits is kept on the log (`__openduct.flow.waits`), not in
  memory: it survives restarts and the loss of a node, goes on once - with the first answer in the log, or its
  timeout, after which it fails or goes on as the step says - and its earlier steps are not run again. Each step
  that waits has its address before the run reaches it, as `{{ links.<step> }}`. The builder has a fields list and a
  preview; the history shows runs as waiting, and the workflow's runs list what each waits for and its address.
  `--studio-url` sets what those addresses start with. A template: *Approve a refund*.

- **Data tables**: a workspace's own tables with typed columns (text, number, boolean, date-time, JSON), kept in the
  broker and the same on every node of a cluster. The *Data table* step gets, counts, inserts, updates (by a
  condition), upserts (by key columns) and deletes rows - a condition is an expression over `row`, columns equal to
  values, or comparisons - and two runs changing one row change it one after the other. The *Keep between runs* step
  (`state`) keeps a workflow's own values between its runs; a JavaScript or Python step with `state: true` is given
  them, and what it leaves there is kept. The Tables page makes tables (empty or from CSV), changes their columns, and
  shows, edits, imports and exports their rows; Test and Preview read tables and write nothing. The template *Keep new
  contacts in a table* uses them.
- App triggers: an app's definition says what starts a workflow from it - a poll (a list asked for every so often,
  each new item run once, oldest first, up to a limit; the first poll starts from now; what was seen kept in the same
  batch as the runs it starts, so a restart or a node's loss neither repeats nor skips an item, and one node of a
  cluster polls at a time) or a webhook (each delivery checked against the app's signature with the secret the
  credential holds; unsigned, forged, old and repeated ones refused; the address registered with the app when the
  workflow is turned on, where its API allows). Triggers for Gmail, Google Sheets, Drive and Calendar,
  Telegram, Slack, Stripe, Shopify, Typeform, Calendly, WhatsApp, WooCommerce, Square, Zendesk, Notion, Airtable,
  Microsoft 365, HubSpot, Mailchimp and Twilio among them - each with recorded tests. The studio's trigger window has an
  *An app* tile, and a template posts new mail from a supplier to Slack.
- `--start-empty-where-no-copy-survived <name>`: by a person's decision, a partition of which no copy kept its log is
  started again empty after thirty seconds without a leader. A partition with a surviving copy is rebuilt from it,
  as under `--accept-surviving-copies`, which this includes.
- A broker asked to stop gives its leadership to the other brokers first, so restarting brokers one at a time leaves
  no partition without a leader.
- Schedules at set times: a cron expression (5 fields, or 6 with the second first), or every hour at a minute, every
  day, weekday, week (on chosen days) or month (on chosen dates, or the last day) at one or more times - in a time
  zone of the schedule's own, UTC unless it says. Across clock changes a skipped time runs once as the clock jumps,
  and a repeated one once, the first time. The studio's trigger window sets them and shows the next runs on the
  schedule's clock (`POST /api/schedule`); `openduct workflow check` prints them. Each time runs once in a cluster,
  as an interval's do.
- AI steps on the AI step's credentials, with its run record: **Classify text** (one category or several, with a
  fallback, other) and **Sentiment** (a label and a score), whose categories and labels are branches with steps of
  their own; **Extract fields** (named fields with types, or a JSON schema); **Summarise** (a text or a list of texts,
  to a length and a style, a long one in pieces). An answer that must be JSON is checked against its schema and the
  model asked once more on a mismatch; **Ask AI** takes a `schema` too. See [AI steps](docs/ai-steps.md).
- Azure OpenAI, Amazon Bedrock, DeepSeek and xAI among the services an AI credential starts from.
- Template: triage customer messages with AI.
- The **AI agent** step: a model that, in each run, chooses tools over several turns to reach a goal, on any model the
  AI step reaches (both API shapes). Its tools are steps - an HTTP request, JavaScript or Python, another workflow,
  an app's action, another agent - each with a name, a description and the JSON schema of the arguments the model
  fills, checked before it runs; `allow` names those that may run. Memory, off by default, keeps each conversation's
  last turns under a key the step names, on the broker (`__openduct.memory`, compacted), forgotten when `clear` holds
  or after `forget_after`. The answer is text or JSON checked against a schema, with one turn to put it right.
  Limits on turns, tool calls, the step's time and tokens; every turn and tool call is in the run's record and shown
  in the studio, where the step is built with its tools. A template: *An assistant that looks up orders*.
- MCP: every workspace is an MCP server (`/mcp/<workspace>`) that offers its workflows marked `tool:` to AI
  assistants - their name, description and arguments - and runs a workflow for each call, kept in its history. Its
  admins make the tokens assistants sign in with (shown once, limited to some tools and so many requests a minute,
  revoked with a click); the address and tokens are on the Settings page. The new MCP tool step calls a tool of any
  MCP server, or lists its tools, under the HTTP step's rules. Protocol 2026-07-28 and the earlier 2025-11-25,
  2025-06-18 and 2025-03-26, over Streamable HTTP. The template "Your price list, as a tool for AI assistants" uses it.
- A chat trigger: a workflow's chat on a page of the studio's own, on a site by a script tag or a frame, or as JSON
  for a front end of one's own. Each message is a run given the message, the conversation's session id, its earlier
  turns (as an AI step's messages take them) and the person's details; the answer is the respond step's or the last
  step's text, shown as the AI step writes it when the run is on the node the message reached. A password, the
  sites it may be on, limits per conversation and per address, and the page's words and colours are the trigger's;
  the studio's trigger window has Try the chat ([studio](docs/studio/chat.md)).
- Answers from your documents, on PostgreSQL with pgvector: **Split text** cuts texts and web pages into pieces (by
  characters, paragraphs, sentences or Markdown headings, with an overlap), each keeping its document and place;
  **Vector store** adds pieces with their vectors (making the table and its indexes when asked, replacing a document's
  old pieces), searches them with metadata filters, a top-k, a least score and a rerank model, and deletes a
  document's pieces; **Ask your documents** answers a question from the passages found and gives back each passage,
  its document, its score and whether the answer cited it. A table's name is checked when the workflow is read and
  every value goes as a parameter. Two templates use them.
- Among the apps: Google Docs, Supabase, Apify, WordPress, GitHub, Jira Cloud, LinkedIn, X, Facebook Pages
  and Instagram, and YouTube - each with its most used actions and recorded exchanges, built from the vendor's API
  reference. Sign-in at the vendor for Google Docs, YouTube, LinkedIn, X and GitHub; keys or tokens for the rest.
- An app's action may wait up to five minutes for its answer (`timeout`, in seconds), for a service that answers only
  when its work is done; 30 seconds is still the default.
- Files between steps: a file in a run is a value - a name, a media type, a size - passed by reference, its bytes kept
  in the log as long as the runs' history. `extract` reads CSV, JSON, XLSX, XLS, text, HTML and a PDF's text into
  rows, data or text; `convert` makes CSV, JSON, XLSX, text, HTML or Base64 files; `file_details` gives a file's
  details and renames it. The HTTP step makes an answer that is a file a file (`response: auto`, `file` or `text`) and
  sends a file (`file`) or a multipart form (`multipart`); the e-mail step takes `attachments`; a webhook's form gives
  each of its files to the run. A run's record lists its files, with a download for members. Limits: 10 MiB a file,
  20 files and 32 MiB a run, 10 files a webhook delivery.
- **CI/CD for workflows.** API tokens for the studio's API, per workspace, made by its admins in Settings: a role
  (never above the maker's, and never more than the maker still has), an expiry (90 days unless said, a year at
  most), optional workflow scopes, so many requests a minute; shown once, kept as a SHA-256, revoked within seconds
  on every node, each request with one logged with its name. `openduct workflow pull`, `diff`, `push` (`--activate`,
  `--prune`, `--dry-run`), `rollback` and `promote` against a running studio (`--studio`, `OPENDUCT_TOKEN` or
  `--token-file`), with exit codes and `--json` for CI: a push checks every file first and changes nothing if one is
  wrong or the workspace lacks a credential, lookup file, data table or workflow it names; files name other
  workflows by name. Workspaces marked as development, test or production, promotion between them (and a Promote
  button in the editor), a switch that keeps people's edits out of production, and each version's source (studio,
  push, promotion, rollback, Git, and the token) in its history. Git sync with GitHub, GitLab and Gitea through
  their REST APIs: Save to Git (one commit, or a pull request) and Deploy from Git, by hand or on a push delivered
  to a signed webhook. Ready-made GitHub Actions and GitLab CI in `examples/ci`.
- A Helm chart (`deploy/helm/openduct`: one node or a cluster, secrets as files, the health probes, rolling
  restarts), OpenTofu modules for one machine on AWS, Google Cloud and Azure, and *Upgrading and rolling back* in the
  deployment guide.

- **Email from any mailbox, and the messengers made complete.** A `mailbox` step and an `imap` credential: a folder's
  messages listed and searched, a message read - its text, HTML, headers, its attachments as the run's files - marked
  seen or flagged, moved, deleted, and the folders listed, over IMAP with OpenDuct's own client (TLS by default,
  STARTTLS, a password or an OAuth token through XOAUTH2 kept fresh with its refresh token; every answer bounded). A
  `mailbox` trigger for each new message, polled once across a cluster and through restarts, starting from now and
  again after a folder is rebuilt; `idle: true` waits for news between polls where the server offers IDLE. A test run
  answers with a sample message. Discord through a bot - send, reply, edit, react, threads, a server's channels, roles,
  answers and follow-ups - and a trigger for slash commands and buttons, checked with Discord's Ed25519 signature, its
  PING answered and each interaction deferred at once. Microsoft Teams through Graph - channels, chats, thread
  replies, Adaptive Cards, teams and channels listed, a message read - and a trigger for new channel and chat
  messages through Graph's change notifications: subscribed when the workflow is turned on, its validation answered,
  each notification's client state checked, renewed every 20 minutes and deleted when it is turned off. Slack: reply
  in a thread, update, delete, react, upload a file, open a direct message, list channels, find a person by email,
  schedule a message. WhatsApp: templates, media, reply buttons and lists, marking read. Telegram: buttons, photos,
  documents, edits, answering a button press, and a trigger for messages and button presses. Google Chat: a person's
  sign-in, thread replies, cards. The app kit gained what they needed: Ed25519 and body-carried secrets on webhooks,
  an address check answered back (`echo`), a delivery's own answer (`answer`), registrations renewed (`renew`),
  actions of several requests (`then`) and bodies sent as they are (`body: raw`). Three templates: a mailbox's
  invoices kept in a table, a Discord slash command answered from a table, Teams channel messages sorted by AI.
- `openduct health --ready` and `GET /ready`: a broker says whether it can be relied on - joined, every partition
  it holds started, led, and level with its leader - not merely whether it answers
  ([deployment](docs/deployment.md#health)). Gauges `openduct_ready` and `openduct_partitions_*`.
- A copy that cannot be rebuilt is set aside and rebuilt from the partition's leader by itself; so is a broker's copy
  of the cluster's own state ([deployment](docs/cluster.md#when-a-copy-is-lost)).
- `--accept-surviving-copies <name>`: a person's decision, for one recovery, that the copies which kept their log
  are to be taken when most copies of a partition were lost
  ([deployment](docs/cluster.md#when-most-copies-are-lost)).

### Fixed

- **An optional secret a credential does not hold reads as not set**, not as `•••`: an app's sign-in can send an
  optional key only when there is one (`{{ If(IsBlank(credential.key), Blank(), "Bearer " & credential.key) }}`).
  Before, a real run sent `•••` in its place - `Authorization: Bearer •••` to the service - and a test run showed a
  header the real run should not have sent. A field left blank is not set either (the studio keeps none). A set key
  is still `•••` in a test run and a preview, and in no run's record or log; a test run with no credential at all
  still shows where each secret goes. A recorded test says a header must not be sent with `null`.
- **Answers packed with gzip, deflate or br are unpacked** for an app's action, an HTTP step and a file fetched: a
  request asks for them, and an answer may be at most 10 MiB once unpacked, so a small one cannot unpack into one
  that fills the memory. One packed another way, or broken, fails the step and says so. Before, a service that
  packed its answers unasked failed the step with bytes no JSON reads. A request that names an `Accept-Encoding` of
  its own reads the answer as it came, and a storage step reads a file as the place keeps it, packed or not.
- An action's own `Content-Type` header is the one sent with its body: a second one, the body's, was sent beside
  it (Contentful's `application/vnd.contentful.management.v1+json`, AWS's `application/x-amz-json-1.0`); an `http`
  step's too.

- An app trigger's `version` may depend on an input: one that gives null or empty text is no version, kept as a
  trigger with no `version` keeps it, so with the input off an item seen once does not run again - in a recording
  too, whose `seen` writes no version as `""` ([apps](docs/apps.md#a-poll)).
- An app action's own header takes the place of its sign-in's of the same name, instead of both being sent: a
  request in `then:` can be signed with a token the request before gave (SeaTable's base token)
  ([apps](docs/apps.md#the-definition)).
- A recorded renewal of an app trigger that registers again does so with the secret `recorded-secret`, as a
  recorded registration does, so what it sends and keeps can be recorded ([apps](docs/apps.md#recorded-tests-of-triggers)).
- A test run answered every call of an app's action with the same recording. An action with several recordings now
  answers with the one whose recorded inputs are the step's, or most like them: a QuickBooks query of payments is
  no longer answered with invoices ([apps](docs/apps.md#recorded-tests)).
- **A list action's `next`, `items`, `result` and `error` read the step's `input`**: a next page that depended on an
  input was never asked for, and a result could not say which record a deletion was of. A poll trigger's `items`
  read its `input` too - its settings and `input.now`, the poll's time. A name that means nothing where it is
  written - `value` in a request's own text, `credential` in what reads an answer - is refused when the definition
  is read, with where it is ([apps](docs/apps.md#the-definition)).
- A test run of a workflow with an app whose address its credential gives (Salesforce, WordPress, WooCommerce) no
  longer fails for want of an address: it shows the request to a stand-in address and gives the recorded answer.
- **PDFs written on a Mac read line by line.** A PDF writer that places each line by moving the page under the text
  (`cm`), as the Mac's does, came out as one long line; where the text is on the page is now followed through the
  page's own moves, saved and put back as the PDF says.
- **An AI step's `max_tokens` is the answer's.** A service that lets its model think before answering counts that
  against the same limit: a short limit gave an answer cut off in its first lines, or an empty text. The step asks
  for no thinking (`thinking: true` to allow it), and an answer that ends at the limit with no text is an error.
- **An agent's memory keeps the tools it called.** A turn is kept whole - the message, each call with what the tool
  gave back, the answer - so the model no longer looks the same thing up again or doubts its earlier answers.
- **`value.x == null` answers for a field that is not there**, however deep; before, only a top-level name did.
- **The editor's header fits a laptop's width**: two rows where one squeezed the name and cut off the On switch.
- **Loops: each item's steps see only their own answers.** A step inside `for_each` that did not run for an item - a
  branch not taken, or a step after a `where` that stopped - still showed the item before's answer, to the item's
  later steps and in the loop's result. Each item now starts with the loop's own steps forgotten.
- A broker new to its cluster - a founder started a few seconds after the first, while the cluster formed - was
  taken for one that had lost its disk: it refused its vote to every partition made before it came, and with two
  such brokers of three those partitions never had a leader (seen as the schema registry never starting). A broker
  is now registered with the controller before it holds a copy of anything; one starting with an empty disk that the
  controller has no record of is new, and its copies vote at once. One on record still catches up before it votes.
- A broker that had begun to stop was handed back, five seconds later, every partition it had just given away - it was
  caught up, as a stopping broker is - and led them until it was killed. A stopping broker now takes no leadership,
  offered or by election; a leader hands a partition back to its first broker only two minutes after taking it over;
  and a stopping broker waits at most five seconds for requests in flight.
- A copy being rebuilt that was its partition's first replica started the group, and so led it with nothing in it -
  under `--accept-surviving-copies`, a partition of which no copy was left came back empty at once, unasked. A copy
  being rebuilt never starts a group.
- A broker's own snapshot was removed at its second clean stop, with the replication log behind it already purged: the
  partition could not start on that broker again ("state machine is behind the purged logs"). Two rolling restarts
  were enough; with every broker restarted twice a partition lost its majority. A snapshot is now removed only when
  another one replaced it and that one reads back from the disk.
- A snapshot whose record could not be read was removed at a start. It is kept, and the copy waits until it reads.
- One partition that could not start stopped every later partition of the broker from starting.
- That a copy was being rebuilt was held in memory only: a broker restarted half way came back able to vote with a
  short log. It is written beside the copy and removed the moment the copy is level with its leader.

## [0.1.2] - 2026-11-20

### Added

- Transactions: a producer with a `transactional.id` writes to several partitions and commits a consumer group's
  offsets together or not at all (exactly-once), on one broker and in a cluster, with `read_committed` consumers,
  timeouts, fencing, and Kafka 4's second transaction protocol. ListTransactions, DescribeTransactions,
  DescribeProducers and WriteTxnMarkers for operators ([protocol](docs/protocol.md#transactions)).
- Log compaction: `cleanup.policy=compact` (or `compact,delete`) keeps the newest record of each key at its offset,
  tombstones delete it, compressed batches included; `delete.retention.ms`, `min.compaction.lag.ms`, and `segment.ms`
  closing segments by time. On one broker or in a cluster ([protocol](docs/protocol.md#log-compaction)).
- A topic's settings changed while it runs (AlterConfigs, IncrementalAlterConfigs): `retention.bytes`,
  `max.message.bytes`, `message.timestamp.type=LogAppendTime`, `min.insync.replicas`
  ([protocol](docs/protocol.md#other-topic-settings)).
- A schema registry built in (`--registry-listen`): Confluent's REST API for Avro, JSON Schema and Protobuf -
  subjects, versions, ids, the seven compatibility levels, references between subjects, soft and permanent deletes -
  kept in a compacted topic and served by every broker of a cluster, over HTTPS and held to access rules
  ([schema registry](docs/registry.md)).

### Changed

- A cluster upgraded from 0.1.1 gains topic settings, compaction and transactions once every broker runs 0.1.2
  (feature levels 2, 3 and 4, [upgrades](docs/upgrades.md)); until then they answer `INVALID_CONFIG`.

### Fixed

- A scheduled workflow could run twice for one time when the node reading the schedule was lost. Each time is now
  claimed before it runs, so it runs at most once, across a node's loss too; a run cut short by that loss is not run
  again ([deployment](docs/deployment.md)).
- The email step's SMTP client is lettre 0.11.24: three advisories.

## [0.1.1] - 2026-11-18

### Added

- Metrics for Prometheus: `--metrics-listen` serves `/metrics` - requests and their durations by Kafka API, bytes
  produced and fetched, connections (open, accepted, refused), sign-in failures, partition offsets, consumer group
  lag, leaderless partitions, and under `openduct start` workflow runs by outcome and AI calls and tokens (totals,
  naming no workspace). Off unless given; beyond the loopback address it needs `--metrics-token-file`. A small
  responder of its own: the broker-only build gains no dependency.

### Fixed

- The Linux programs of a release ran only on glibc 2.39 or newer (Ubuntu 24.04 and later), because they were linked
  against the build machine's own glibc; NVIDIA Jetson's JetPack 5 and 6, Ubuntu 20.04 and 22.04, Debian 12 and RHEL
  9 could not start them. They are now built against glibc 2.28 (zig as the linker, through cargo-zigbuild), the
  release fails if either program needs anything newer, and CI runs them, with a JavaScript and a Python step, on
  Debian 10, Ubuntu 20.04 and Ubuntu 22.04, on x86-64 and ARM64.
- Salesforce: a rotated refresh token is kept for the run, so a second sign-in after a session ends no
  longer stops the pipeline; a used-up one (`invalid_grant`) stops it saying so, and points to client
  credentials or a JWT.

## [0.1.0] - 2026-11-17

### Added

- Secrets are never read from the environment. A pipeline names them `secret:NAME` (or `secret:NAME.field`): in
  the studio its own workspace's credentials (checked as it is written; a missing one is named, a replaced one taken
  up without a restart), on the command line `pipeline run --secrets-file`, a file only its owner may read. `env:` is
  refused everywhere and `file:` in the studio. The cluster secret comes from `--cluster-secret-file`, tiered
  storage's keys from `--tier-s3-access-key-file` and `--tier-s3-secret-key-file` (or a role), a client's password
  from `--password-file`; one of the old variables still set stops OpenDuct with where it goes now. Compose,
  Kubernetes and OpenTofu give every secret as a file under `/run/secrets`.
- Workflows run several at once (`runs_at_once`, 10 unless set), through a few connections a node shares; a
  partition with one copy rests its Raft clock; runs are kept and positions committed in batches. Measured with
  `tests/load.rs`: 1,000 workflows idle on 86 connections and run about 8,000 records a second on one node.
- The first working broker: the Kafka wire protocol for producing (idempotent producers included), fetching with
  long polling, offsets, topics (create, list, delete, retention) and consumer groups. It runs on an in-memory
  store or a durable on-disk log. `docs/protocol.md` lists exactly what is supported.
- Limits on every resource a client could exhaust:
  - request size, and a broker-wide request-memory budget;
  - connections;
  - fetch answer size;
  - request-read, idle and write timeouts.
  - the command's own client takes at most 64 MiB in an answer, and memory only as bytes arrive.
  - lengths inside a request or answer: a list, string or byte string that claims more than was sent is refused
    before memory is reserved for it (the Kafka protocol library is built with this change, see
    `vendor/kafka-protocol/OPENDUCT-CHANGES.md`).
- Clean shutdown on SIGTERM and Ctrl-C, without waiting out long polls.
- Replication: each partition kept by several brokers, a Raft group per partition with a controller for topics,
  placement and producer ids. Leaders spread over the brokers; a broker can be lost without losing a write;
  brokers join and leave and partitions move while clients carry on (`openduct cluster status | rebalance |
  remove-broker`); mutual TLS between brokers.
- Consumer groups spread over coordinators: committed offsets in the partitions of an internal topic, each group
  coordinated by the leader of its partition.
- Tiered storage: older segments kept in S3-compatible storage and read back from it.
- Security on the client port: TLS 1.3, sign-in with SCRAM-SHA-256/512, OAuth bearer tokens or client
  certificates (PLAIN over TLS only), access rules that deny by default, and quotas and connection limits for each
  principal. The broker refuses to listen openly without them. `openduct user add | remove`.
- Upgrades one broker at a time: versioned formats on disk and between brokers, and feature levels that rise only
  once every broker has them.
- Leader epochs: each batch is stored in the epoch of the leader that wrote it (0 for a broker on its own, the
  Raft term in a cluster, the same bytes on every copy). ListOffsets answers each offset's epoch, and
  OffsetForLeaderEpoch (API 23) where an epoch ended, so consumers can check their position after a leader change.
- Topic ids, and DeleteTopics by id.
- ListGroups and DescribeGroups: the groups each broker coordinates, with members or with committed offsets only,
  their state, members (client id and host) and assignments, as Kafka's group tools show them; a principal sees only
  the groups it may describe.
- DeleteGroups and OffsetDelete: a group with no members forgotten with its offsets, or its offsets of some
  partitions removed - never those of a topic its consumers subscribe to; replicated in a cluster like a commit.
- DescribeCluster and DescribeConfigs: the brokers and the controller, and the settings of a topic or a broker - only
  those OpenDuct acts on, with the values it acts on, read-only; a topic a principal may not see is refused whether
  it exists or not.
- IncrementalAlterConfigs: a topic's retention.ms changed or put back to for ever, through the controller in a
  cluster; every other setting refused with its name.
- CreatePartitions: partitions added to a topic, placed as a new topic's are or on the brokers named; never taken
  away. In a cluster each new partition knows the entry that made it, so a broker back with an empty disk treats
  it rightly.
- DeleteRecords: a partition starts later from now on - kept across restarts, carried in cluster snapshots,
  segments before it removed - as Kafka Streams uses it to purge its repartition topics.
- The `openduct` command: `serve`, `topic create`, `topic list`, `topic delete`, `send`, `read` and `health`.
  Every `serve` option can also be set by an environment variable.
- `openduct send` sends messages from the command line or standard input, with keys partitioned as other Kafka
  clients partition them. `openduct read` prints what a topic holds (as values, or as JSON with every detail),
  follows it, and resumes under a group name. It reads gzip, snappy, lz4 and zstd batches.
- A user guide: getting started, concepts, connecting applications, running in production, a command reference
  and troubleshooting.
- Expressions (`openduct-expr`) in CEL, the Common Expression Language: its standard functions with the math,
  sets, encoders, bindings and regex extensions and the strings extension's text functions, plus `round`, `sum`,
  `sha256` and two more ways to read a time. For business data, every number is a decimal and an operation on
  null gives null, as in SQL. Mistakes are found when an expression is compiled and said in plain words, with
  where they are; limits on size, nesting, steps, time and answer size keep any expression or message from taking
  over. Every example in the guide is a test (`docs/expressions.md`).
- Pipelines (`openduct-pipeline`, `openduct pipeline check | test | run`): read a topic, then `let`, `where`, `each`,
  `map`, `key` and `headers`, then write another topic. Results are written before progress is committed, a
  message that fails goes to an `on_error` topic with the reason (or stops the pipeline), and copies of a
  pipeline share the topic as one consumer group.
- Sixteen worked pipeline examples, each a test of its exact output.
- Connectors (`openduct-connect`): a pipeline's `from:` or `to:` can name a system instead of a topic (one side is
  always a topic). Secrets come from `env:` and `file:` values and are never shown. `http` polls an API with
  expressions for its records, position and next page, and carries on from its saved position; `webhook` receives
  signed POSTs and answers 202 only once a delivery is stored; `elasticsearch` indexes by key through the bulk API
  and sets refused documents aside; `s3` writes gzip JSON-lines objects to S3 or any S3-compatible store, signed
  with Signature Version 4, committing only what is stored. TLS is rustls with ring.
- The `mqtt` connector, both ways, for devices and machines (MQTT 3.1.1, with its own client). Reading
  subscribes with QoS 1 in a persistent session and acknowledges each message only once it is in the topic, so
  nothing a device sent is lost across a stop; writing publishes by key and counts a batch as stored once the
  MQTT broker has acknowledged it. `mqtts://` trusts the system's CAs or a private one, and can present a client
  certificate. A refused login, subscription or certificate stops the pipeline with the reason.
- The `modbus` connector: named values read from machines, meters and PLCs over Modbus TCP on a schedule, as
  one JSON message per read. Registers as 16-, 32- and 64-bit whole numbers and floats, in either word order,
  single bits of status words, coils and discrete inputs, and exact scaling. Neighbouring values are read in one
  request and gaps are never read; `changes_only` writes a reading only when it changed. Its own client checks
  every answer, and a refused read stops the pipeline with the reason.
- The `kafka` connector, both ways, for topics of another Kafka-protocol cluster (Kafka 2.4 or later, or another
  OpenDuct). Reading is as a member of a consumer group there, with Kafka's standard consumer protocol, so copies
  of a pipeline share the partitions, and each partition's offset is committed in that group only once what was
  read is stored. Writing places keys as Kafka's own clients do, waits for every replica (acks all), can compress
  with gzip, snappy, lz4 or zstd, and sets aside a message the topic refuses with the cluster's reason. TLS (the
  system's CAs or a private one, and client certificates) and SASL sign-in with SCRAM-SHA-512, SCRAM-SHA-256 or
  PLAIN (PLAIN only over TLS); the cluster's SCRAM proof is checked too. Tested against Apache Kafka 4.4.
- The `postgres_cdc` connector: every row inserted, updated and deleted in chosen tables of PostgreSQL 10 or
  later, from its logical replication with the built-in `pgoutput` plugin, so nothing is installed on the
  database. The first time, the rows already there are read too, from the same moment the stream starts from.
  Values keep their types (exact numbers, JSON as JSON); each change is keyed by table and primary key; a
  transaction is confirmed to the database only once it is stored, so nothing is lost while the pipeline is
  stopped. Its own client signs in with SCRAM-SHA-256 or MD5 (and a password in clear only over TLS) and checks
  the server's SCRAM proof.
- The `mysql_cdc` connector: every row inserted, updated and deleted in chosen tables of MySQL 8.0 or 8.4, read
  from the binary log as a replica reads it, so nothing is installed on the database. The first time, the rows
  already there are read too, in one consistent snapshot and without locks; the pipeline saves its binary log
  position only after a transaction's rows are stored. Values keep their types (exact decimals, JSON as JSON,
  ENUM and SET as text, TIMESTAMP in UTC, binary as hex); every event's CRC32 is checked. Its own client signs in
  with caching_sha2_password (encrypting the password to the server's key without TLS) or mysql_native_password.
- The `mongodb_cdc` connector: every document inserted, updated, replaced and deleted in chosen collections of
  MongoDB 6.0 or later (replica sets, sharded clusters, Atlas), from its change streams with MongoDB's own Rust
  driver (over rustls). The first time, the documents already there are read too; the stream's resume
  token is saved only once the changes before it are stored. Updates carry the whole document, what changed, and
  the document as it was where the collection keeps it; values are plain JSON (object ids as hex, dates in UTC,
  exact decimals).
- The `salesforce` connector, both ways, through the REST API with OAuth 2.0 (client credentials, a JWT signed
  with the app's private key, or a refresh token; a session that ends is begun again). Reading polls one object
  with SOQL through `queryAll`, so deletions are seen, in the order records last changed, with a position of time
  and id that neither skips nor repeats a record. Writing upserts by an external id (or inserts, or updates by
  Id) 200 records a call, and sets aside a record Salesforce refuses with its reason. Tested against a stand-in
  for the API until an org is given.
- The `servicenow` connector, both ways, through the REST Table API, with basic sign-in or OAuth 2.0 (the
  password grant or client credentials; a token that ends is got again). Reading polls one table in the order
  records were last updated, with a position of time and id that neither skips nor repeats a record, and an
  encoded query of the pipeline's own. Writing inserts, updates by `sys_id`, or upserts by a field of the
  pipeline's choosing, and sets aside a record ServiceNow refuses (a data policy, a business rule) with its
  reason. Tested against a stand-in for the API until an instance is given.
- The `snowflake` connector, both ways, through the SQL API, signed in with a key pair (a JWT, renewed before its
  hour ends) or a programmatic access token. Reading polls one table in the order of a column that grows and a
  unique id, with a position bound to the query that neither skips nor repeats a row; values become plain JSON
  (exact numbers, ISO 8601 times, semi-structured values as JSON). Writing inserts or merges many rows a
  statement, each value cast to its column's type, with a request id so a statement sent again is not run twice;
  a row Snowflake refuses is set aside with its reason. Statements still running are waited for, and answers in
  several parts read whole. Tested against a stand-in for the API until an account is given.
- The `opcua` connector reads named values of a machine, PLC or SCADA server as they change, through an OPC UA
  subscription: signed and encrypted by default (Basic256Sha256, Aes128_Sha256_RsaOaep or Aes256_Sha256_RsaPss),
  a server's certificate trusted only once it is moved to the trusted folder, anonymous or a user and password,
  and a deadband for numbers. The first connection must succeed; a dropped one is made again with the
  subscription. Built on async-opcua (MPL-2.0, pure Rust), held at one commit of its repository because the
  released 0.19.0 has a known RSA timing weakness, an unmaintained YAML parser and no early check of a message's
  declared size. Tested against a real OPC UA server, including a server that declares a message too large.
- `openduct pipeline run` logs what connectors report as they go (a connection made again, messages a cluster
  removed before they were read); `RUST_LOG` sets the detail.
- Example applications:
  - sensor telemetry, in Rust;
  - a broker embedded in your own program, with a durable log.
- End-to-end tests over TCP with an independent Kafka client (rskafka).
- Hostile-input tests (`crates/openduct-hostile`): every place OpenDuct reads bytes it did not write - Kafka requests,
  record batches, segment files, expressions, pipeline files, MQTT packets, PostgreSQL replication messages, MySQL
  binary log events, and requests to a running broker - fed mutated input with a fixed seed in every test run, and
  fuzzed with cargo-fuzz in CI (`fuzz/`).
- CI: format, lint, tests on Linux and macOS, cross-compile checks for 64-bit and 32-bit ARM and static Linux, a
  licence and advisory check, and the client checks.
- Project governance:
  - Apache License 2.0;
  - Contributor License Agreement;
  - Code of Conduct;
  - security policy;
  - contribution guide.
