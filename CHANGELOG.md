# Changelog

All notable changes to OpenDuct are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.1] - 2026-12-30

### Security

- **An e-mail's subject and addresses stay on one line.** A line break in a subject given to the Gmail app could add a
  header to the message, such as a hidden recipient, when the subject held text from outside: a form, a webhook, an
  e-mail. The Gmail app and the `email` step now send a line break in a subject as a space (the `email` step refused
  it before), and the Gmail app refuses one in an address, a Message-ID or a thread's id and sends nothing. A file's
  name cannot add a header to a draft either. Subjects with letters outside ASCII are written as mail headers want
  them. An app of your own says which of its inputs are one line with `one_line`
  ([apps](docs/apps.md#one-line-inputs)).
- **A failed run's error holds none of its secrets.** An error could quote a key: in the address of a request nobody
  answered, or in what a service said back. It then went where the error went: a chat, a kept run, CatchErr, a log
  stream. What a run was handed - a credential's secret fields, a token fetched or renewed on the way, what signed a
  request - now shows as `•••` in all of them, and an address is said without its query
  ([what an error never says](docs/studio/runs.md#what-an-error-never-says)). **What to do after the
  update:** runs kept before it are not changed, and a run's values are kept unless you chose otherwise. Where a
  failed run's error shows a key, or was sent to a chat or a log stream with one, change that key.

### Added

- **The formula guide covers the newer functions.** Matching what people type (`unaccent`, `similarity`,
  `edit_distance`), numbers and dates as a document writes them (`value` with a style, `number_style`,
  `amounts_in`, `date_order`, `DateValue` with an order), and `links_in` and `spreadsheet_safe`: each with examples
  that are run as a test ([formulas](docs/formula-guide.md#matching-what-people-type)).
- **MCP: the workflows themselves, for an assistant.** A token for a workspace's MCP server may be given a scope
  over the workflows beside their tools (*Workflows* when it is made): *see and try* lists the workflows it
  reaches, reads one, tries it in a test run that sends nothing and reads its runs; *see, try and run* also runs
  one that is on. Six tools named `openduct_...`. None changes a workflow or touches a credential; a workflow that
  hides its runs' values is not tried and its runs come without them; a token made for chosen tools reaches those
  workflows only ([MCP](docs/studio/mcp.md#the-workflows-themselves-for-an-assistant)).
- **Retrieval: the question reworded, and passages cut to what answers.** A search of documents can have a model
  reword the question and search each wording, and cut each passage found to the sentences that answer - a
  sentence that is not in the passage is dropped. A test run shows the rewording and sends nothing
  ([documents](docs/studio/documents.md)). Tried against stand-ins of the model and the store.
- **Studio: a security report of what is weaker than it could be.** *Settings, Security report* gives a
  workspace's admins its findings, the worst first, each with what to do: webhooks that ask nothing of their
  caller, keys written into steps, steps sending over plain HTTP, command, SSH and code steps, credentials without
  TLS, credentials nothing names, shared credentials, admins with a password alone, API tokens lasting more than a
  year. The installation's admin also gets every workspace's and the installation's own settings: the studio over
  plain HTTP, cookies not marked Secure, the machine's network reachable, commands, SSH trust on first use, admins
  without a second factor, an identity provider that makes an account for anyone, and no log streaming. A finding
  names things, never values. `GET /api/security-report` ([the security report](docs/studio/security-report.md)).
- **Studio: policies on the steps, apps and credential kinds workspaces use.** The installation's admin sets a
  policy for every workspace and, if wanted, one for a workspace (*Settings, Policies*); both apply. Each holds
  three rules - kinds of steps, apps, kinds of credentials - each all, only these, or all but these; a misspelt
  name is refused, not ignored. A workflow is checked wherever it is read to be run: saving, testing, previewing,
  turning on, its trigger on any node, webhooks, chats, forms, MCP calls, a workflow run by another, and CI/CD
  pushes, promotions and Git deploys all refuse a step a policy refuses, and a workflow already on stops and says
  why. A credential of a refused kind cannot be made, named in a saved workflow, or read by a run, a preview or a
  pipeline. Changes are audited ([policies](docs/studio/policies.md)).
- **Studio: log streaming of audit entries and runs.** The installation's admin sends audit entries, every finished
  run or failed runs only to up to 10 places (*Settings, Log streaming*): a webhook (the event's JSON, signed with
  HMAC-SHA256 when a secret is set), a syslog server (RFC 5424 over TLS or plain TCP) or a Sentry project. Each
  place has its own queue on each node: in order, each event tried 5 times, at most 1,000 waiting, what is dropped
  counted. Secrets are sealed and never shown; changes are audited; a run's event carries the workflow, how it
  ended, the step and the error, never records or outputs ([log streaming](docs/studio/log-streaming.md)). Tried
  against stand-ins of each, not a live syslog server or Sentry.
- **Studio: credential values kept in outside stores of secrets.** A credential's field may read
  `secret://<store>/<path>#<key>`, the store another credential of the workspace: AWS Secrets Manager, HashiCorp
  Vault (KV version 2, by token or AppRole), Azure Key Vault, Google Secret Manager, 1Password Connect or Infisical.
  It is read when a run uses the credential, as that run may use the store, kept in memory a minute and nowhere
  else - never in a run's record, the audit log or the log; a test run reads no store, and a credential's check
  says whether the store answers. Store addresses go through the workflows' network guard and follow no redirect.
  Pipelines refuse a credential read from a store, for now ([credentials](docs/studio/credentials.md)). Tried
  against a stand-in of each store, not live accounts.
- **Studio: personal credentials and credential sharing.** A credential is the workspace's or a person's own
  (*Personal* when it is added). A personal one is used only by workflows its owner, or someone they share it with,
  saved, and by their previews; only its owner changes, renames, checks or shares it. Any credential can be shared
  with other workspaces where the sharer may change credentials, and is found there under its name - never over a
  name the workspace has. Runs check it at every read, acting as the person who saved the running version; what
  acts as no one (pipelines, Git deploys, alerts, a webhook's check) uses no personal credential. A mark as a
  production account follows a credential into the workspaces it is shared with, and one that is shared keeps its
  name until the shares end. At most 50 people and 20 workspaces a credential; the audit log names each share
  ([credentials](docs/studio/credentials.md)).
- **Vector stores on Supabase.** `store: supabase` keeps and searches pieces in a Supabase table through the
  project's REST API and a search function (`match_documents` unless another is named), on the Supabase app's own
  credential: the same add, search and delete as the other stores, by cosine or inner product
  ([vector databases](docs/studio/documents.md#vector-databases)). Tried against a stand-in of the API, not a live
  project.
- **Pipelines: Preview on the topic's newest messages.** The Pipelines page's box of pasted messages and its Test
  are gone: **Preview** runs the pipeline, as it is being edited, on the newest five messages of the topic it reads -
  real messages, read only - and shows each as it came in with what it would write, that its `where` leaves it out,
  or why it would go to `on_error`; a topic with none says so, and nothing is written. `POST /api/pipelines/preview`
  with `{"source"}`; `POST /api/pipelines/test` stays for scripts ([pipelines](docs/pipelines.md#in-the-studio)).
- **WooCommerce: products, prices and stock of your own shop.** `list_products` (by text, SKU, status, kind,
  category, on sale, in or out of stock, changed since), `get_product`, `update_product`, `set_price` (the everyday
  price, the sale price, or the sale ended) and `set_stock` (a number, or in stock, out of stock, on backorder),
  each for a product or one of its variations ([its README](apps/woocommerce/README.md)). Tested against recorded
  exchanges.
- **Calendar bookings: never twice, invitations only when asked.** Google Calendar's `add_event` takes a `key` of
  your own for the booking - the event's id is made from it, so a second try adds no second event and sends no
  second invitation, and `get_event` finds the event by the same key - a `timezone` written on the event, and
  `meet` for a Google Meet link; nobody is e-mailed unless `tell_guests` is on. Microsoft 365's `add_event` takes
  `attendees`, `description`, `location`, a `key` (the transaction id) and `online_meeting` for a Teams link; its
  description says that Microsoft always e-mails the people listed
  ([Booking safely](apps/google_calendar/README.md#booking-safely)). Tested against recorded exchanges.
- **Discord: a trigger for messages posted in a channel.** `message_posted` starts a run for each new message in a
  channel, once, asked every minute: every message, only those that start with a word such as `!img` (the run gets
  what follows it), or only those that mention the bot, which works without the Message Content intent. The run
  gets who wrote it and the files attached; bots' messages start nothing unless asked. Its README says what the bot
  must be allowed, and why a channel it cannot read looks like a quiet one
  ([its README](apps/discord/README.md)). Tested against recorded exchanges, not in a live server.
- **Bluesky: links that can be clicked, and link cards.** Each web address in a post's text is now marked as a
  link (Bluesky shows an address as plain text unless the post says where it is, counted in UTF-8 bytes);
  `card_url`, `card_title`, `card_description` and `card_image` put a link card under the text, its picture
  uploaded first with the new `upload_image` action. A new formula, `links_in(text)`, gives the addresses a text
  holds with where each is, in characters and in bytes. The daily LinkedIn and
  Bluesky template posts the story as a card. Tested against recorded exchanges, not on a live account.
- **Google Maps: places by trade and area.** `search_places` (what Google Maps finds for "plumbers in Leeds", up to
  60), `nearby_places` (around a point, up to 20) and `place` (one place by its id) on Google's Places API (New),
  with your own API key. `fields` says what to ask for about each place, which sets what Google charges; each
  action's description says what Google's terms let you keep ([its README](apps/google_maps/README.md)). Tested
  against recorded exchanges, not against Google.
- **A Hugging Face app.** `hugging_face` reads the Hub: models, datasets and Spaces for a topic (the trending, the
  most liked or downloaded, the newest), one of them in full with what its card says, and the day's papers; a
  workflow can start at each new model or paper. Public data needs no account; a user access token is optional,
  for private and gated repositories and a higher rate ([its README](apps/hugging_face/README.md)). Tested against
  recorded exchanges, not against the live Hub.
- **Numbers and dates read the way a document writes them.** `value(text, style)` reads `1.250,00` as 1250 in
  `"1.234,56"` and refuses what does not fit the style; `number_style(text)` and `date_order(text)` find the style
  and the order of numeric dates from the page itself and say when it does not settle them; `amounts_in(text,
  style)` gives every number the page writes, so an amount a model made a thousand times smaller is not among them;
  `datevalue(text, "day_first")` reads a date in a given order. In `extract`, a
  number or date field with `as_written: true` is copied by the model as printed and read by the step, which keeps
  `raw` beside the value and lists under `unread` what it could not read for sure
  ([AI steps](docs/ai-steps.md#numbers-and-dates-as-written)).
- **Checking e-mail addresses.** An `email_check` step sorts one address or a list into good, risky and bad, with
  reasons: the address's form, whether its domain takes mail (MX records in DNS, each domain looked up once,
  within a time), role addresses (`info@`), disposable providers (a bundled CC0 list) and, as a flag of its own,
  free mailboxes. It never probes a mailbox, sends only the domain to DNS and nothing to a model
  ([data steps](docs/studio/data-steps.md#checking-e-mail-addresses)). Not yet: a domain's SPF and DMARC, a plain
  DNS lookup step, a form in the studio.
- **Checking an invoice a model or OCR read.** An `invoice_check` step takes the record that was read and checks
  it by named rules, with no model: each line's quantity times rate, the lines against the subtotal, each tax line
  against its own rate and base, the total, all to the cent; zeros; credit notes and negative lines sent to a
  person with their signs as they are; a currency sign that could be several currencies; the buyer taken for the
  supplier; dates; and every amount looked for among the numbers the document itself writes, which catches an
  amount read a thousand times too small where every sum still balances. It gives a duplicate key of supplier and
  number together, and the file's hash ([e-invoices](docs/studio/e-invoices.md#checking-an-invoice-read-by-a-model)).
  Not yet a form in the studio.
- **Where each extracted value came from.** With `sources: true`, `extract` (and Ask AI with a `schema`) asks the
  model for the exact words each value was read from and checks them itself: that the quote is in the text, and
  that the value is in the quote, numbers and dates read the way the document writes them. A value the text does
  not support - an invented row, a blank amount filled in, an amount a thousand times too small - is named under
  `unsupported` and sends the result to review, fails the step or is only reported (`unsupported: review | fail |
  keep`); fields marked `derived` are listed as calculated. A PDF's own text is read for the check
  ([AI steps](docs/ai-steps.md#where-each-value-came-from)). Not yet a form in the studio.
- **SQL steps write a list of rows in one step.** `write_rows` on the `postgres`, `mysql` and `sqlserver` steps
  takes a list of records and a table, and adds them - or, by a `key`, adds new rows and updates those already
  there - in statements cut to what the database takes, in one transaction when asked. The answer is counts:
  `inserted`, `updated`, `unchanged` ([SQL databases](docs/studio/sql-databases.md#writing-many-rows)). Tested
  against PostgreSQL and MySQL; SQL Server's statements are checked as text only. Not yet a form in the studio.
- **Finding the row people meant.** A `match` step takes what someone typed and finds the rows of a list it most
  likely means - a product, a customer, a place - with no model: typos, missing accents and other names (a
  `synonyms` list) are allowed for, a code or barcode typed wins outright, and a row whose numbers disagree with the
  numbers typed is never a match (*dipirona 500* is not the 1 g one). It says when the best match is clear enough to
  act on, and when nothing matched ([data steps](docs/studio/data-steps.md#finding-the-row-people-meant)). Three
  formula functions do the same for single values: `unaccent`, `similarity` (as PostgreSQL's `pg_trgm` scores) and
  `edit_distance`. Not yet a form in the studio: the step is written as text there.
- **Telegram: audio and voice messages.** *Send audio* shows a file in the chat's music player with its title and
  performer; *Send a voice message* shows it as a voice message to play. Each takes a run's file, an address or a
  Telegram file_id, and gives the message's id and the file's file_id. The morning podcast template sends each
  episode to a Telegram chat too, when one is set. Tested against recorded exchanges, not a live chat.
- **A test run's `make_image` gives a stand-in picture.** One for each picture asked for - a transparent dot, a real
  PNG named as a real run names it - so the steps after it (an upload, an attachment) are tried too, as after
  `speak`. The featured image template's test run now goes on to set the picture on the post
  ([AI steps](docs/ai-steps.md)).
- **Custom roles in the studio.** A workspace makes its own roles from a fixed set of permissions - build and change
  workflows, turn them on and off, run them by hand, credentials, data, members, the audit log, settings - beside
  Admin, Editor and Viewer, and gives them in Members or through an identity provider's groups (`custom_role` in a
  sign-in rule). A workflow that is on runs what is saved, so changing, restoring or deleting one takes the
  permission to turn it on. Someone managing members through a custom role gives only what they hold
  ([roles](docs/studio/roles.md)).
- **Two-factor sign-in in the studio.** After the studio's own password or an LDAP directory's, a code from an
  authenticator app, or one of ten recovery codes shown once; a workspace's admins can ask it of everyone who opens
  the workspace. A code's time step is taken once, wrong codes lock the person for 15 minutes, longer each time up to
  a day, and the key is kept sealed. A person signed in through OpenID Connect, Entra ID, SAML or a sign-in proxy is
  asked for a second factor there; a directory checks a password alone, so its people turn the studio's code on,
  confirming with the directory's user name and password. Sessions now say how they were signed in; one made before
  counts as the password alone
  ([two-factor sign-in](docs/studio/two-factor-sign-in.md)).
- **Google Sheets rows by column name.** *Add a row by column names* takes a record of column names and values and
  puts it in the order of the sheet's header row - a column moved in the sheet no longer puts values under the wrong
  heading - leaving blank what it does not name and refusing a name the sheet does not have, with the sheet's
  columns; an empty sheet gets a header row of the record's names. *Update the row with this key, or add it* finds
  the first row whose key column holds the record's value and changes only the columns it names, else adds the row.
  **Every write to a sheet now keeps text that would run as a formula as plain text** - text starting with `=`,
  `@`, or `+` or `-` when it is not an amount gets a `'` in front, which the sheet hides - so a value a stranger
  typed into a form as `=IMPORTXML(...)` is no longer a formula the sheet runs. Numbers, amounts and dates are still
  read as typed. **A change for workflows that write a formula on purpose** (such as `=SUM(...)`): give that step
  `formulas: true`. The new formula function `spreadsheet_safe` does the same for any value, such as one written to
  a CSV file. The engine's `header_row:` gives any app with positional rows the
  same ([apps](docs/apps.md)). Tested against recorded exchanges, not a live spreadsheet.
- **Devices on Device Connect, for agents and workflows.** Lab instruments, robots and sensors on Device Connect
  (the open framework Anthropic's Model Hardware Standard is built from), reached over NATS with OpenDuct's own
  client (TLS, a `.creds` file, an NKey, a token or a password; no new dependency), through a `nats` credential. A
  `device_connect` source and sink for pipelines; a `device_connect` step that calls one function of one device; a
  `device_connect` trigger, a run for each event of the devices and events it names, every node listening in one
  NATS queue group so each event runs once; and an agent's device tools (`list_devices`, `call_device`). A function
  the device's driver marks as only reading may be called from a formula; any other only when the step names it as
  written, or the agent's `functions` names it. A preview calls only what reads, a test run nothing (a step's
  `sample` stands in), and a call that may have reached the device is never sent again. A workflow made from an
  agent's run turns its device calls into steps, with an approval first where the agent had to ask. The builder
  lists the registry's devices, their functions and events to choose from (`POST /api/devices/discover`). Templates
  for labs: a morning check of the lab's instruments, and an overnight run that alerts when a reading drifts
  ([Device Connect](docs/connectors/device_connect.md)).
- **Limits on what reaches a device.** `limits:` on every connector that writes to a device - MQTT, serial, BACnet,
  CAN, ROS 2 and Device Connect - and on the device step and tools: bounds on each field (`min`, `max`, `one_of`)
  and how many writes in a while. A value outside them is not sent, and the run says why
  ([limits](docs/connectors.md#limits-on-what-reaches-a-device)).
- **Claris FileMaker and Stackby apps.** FileMaker's Data API lists, finds, reads, creates, changes, duplicates and
  deletes records, runs a script and reads layouts and scripts; it signs in with a user name and password that open a
  session, closed after the run. Stackby lists, adds and deletes rows, lists columns and creates tables, stacks and
  workspaces, with a trigger for a new row; it signs in with a key in a header. Both are tested against recorded
  exchanges, not a live account.
- **A shared workflow's contract, held for every caller.** `contract:` beside the trigger says what a workflow takes
  (`input`: each field's type, `required`, `choices`, and for text a `format` - `datetime`, `date`, `timezone`,
  `email`, `url`, `uuid`; `strict`, true unless it says, refuses fields it does not name) and what it answers
  (`answer`, or `outcomes` each with its own fields, the answer naming one in `outcome`). The input is checked before
  anything runs, whichever way it is called: a `run_workflow` step fails naming the workflow, every problem and the
  caller; a webhook and a run started through the API answer `422` with the problems; a form shows them beside its
  fields; an MCP call is told what to correct. A run that ends well without its answer - a required field missing or
  blank - fails with `answer missing slot_start` and goes to CatchErr, never a quiet success. Its answers say which
  workflow, version and run gave them (a webhook's headers `openduct-workflow`, `openduct-version`, `openduct-run`; a
  tool's `_meta`; a `run_workflow` step's `workflow`, `version` and `answer`). A `run_workflow` step's `key` (with
  `for: 24h`, at most 7d) gives a call made again with the same input the first answer without running it again, and
  refuses the same key with another input. The editor's *Uses* view lists under *Used by* the workflows that run it
  and what a change to the contract would break, before it is saved (`GET`/`POST /api/workflows/<id>/callers`);
  `openduct workflow check <file> --workflows-dir <dir>` fails on a caller that would break, naming it and its step,
  and `openduct workflow test` shows a sample the contract refuses. A workflow without a contract is as it was
  ([shared workflows](docs/studio/shared-workflows.md)).
- **A conversation that fills in fields.** The `intake` step (*Fill in fields by conversation*) collects a record -
  which flat, what kind of problem, how urgent - over the messages a person sends, one run each: a model reads only
  what each message gives for the fields, held to each field's type and choices, and the step's own rules ask the
  first field still empty (with buttons for its choices), count tries and hand the conversation to a person past
  them, show a summary to confirm, and take corrections. Taps, yes and restart words are read with no model. The
  model is never sent who wrote, the record or an earlier message. Each sender's record is kept in a data table (or
  PostgreSQL, Redis, MongoDB, as an agent's memory), with its history, and starts afresh after `expires`. It sends
  nothing: its `reply` and `buttons` go out through the channel's step. The step's window plays a conversation
  through its settings, and kept cases play one with recorded model answers (`conversation`)
  ([a conversation that fills in fields](docs/studio/intake.md)).
- **A test workspace that cannot reach real customers.** A workspace marked development or test reaches only the
  people on its test list (phone numbers with their country code, e-mail addresses or domains, chats). Before an app's
  action sends, the guard in the engine reads whom it names. Apps mark those inputs (`recipient:` phone, email, chat
  or attendees) on Twilio, WhatsApp, Gmail, Telegram, Slack, Google Calendar and the rest of the messaging catalogue.
  A send to anyone not on the list is held whole, never half sent: the step's result is `{held: true, would_send,
  recipients_blocked}`, the credential's secrets masked, and the run carries on. This covers a workflow's own steps,
  the workflows it runs, agents' tools, approvals' messages and the `email` step. Test sends are marked `[TEST]` (on
  by default). A calendar event's attendees not on the list are taken off it, and no invitation goes. An HTTP step to
  a messaging service's host is held unless an admin lets that host through, and `workflow check` warns about it; so
  is an action that names no one the guard can check (its recipients left empty). A credential marked as a production
  account, or recognised as one (a live Stripe or Mollie key, a sign-in whose app has a sandbox apart), is refused
  there, and `push` and `promote` warn about it. Test customers are known in every workspace: a run whose event names
  one gets `value.test_identity: true`, and a daily check finds any met in production. Try the guard runs a workflow
  with recipients not on the list and expects every send held. `openduct app check` asks for the marking on messaging
  apps ([testing safely](docs/studio/testing-safely.md)).
- **E-mail sent once, and never to an address that bounced.** The `email` step sends through a provider as well as
  a mail server - `via: postmark`, `resend`, `ses`, `sendgrid`, `mailgun`, `brevo` or `mailjet`, on the customer's
  own credential - with the same fields everywhere, each provider's limits stated. `once: 'verify:{{ value.user_id
  }}'` (on the `email` step and on an app's action marked `sends: email`) keeps a send ledger per workspace: a send
  already made answers what was recorded with `already_sent: true` and sends nothing; a send whose answer never came
  is tried again with the same key where the provider keeps keys (Resend), and otherwise is not tried again - it goes
  to a person as "may have been sent; check the provider's log", whose *Run this one again* sends it anyway. A
  workspace suppression list keeps hard bounces, complaints, unsubscribes and addresses added by hand (and soft
  bounces after 3 in a row): every send leaves them out and says so in `suppressed`, or fails with `on_suppressed:
  fail`. A `suppression` step keeps the list from delivery events, which Postmark (`delivery_event`), Resend and
  SendGrid (`email_event`, signed) and a new Amazon SES app (`email_event`, with sending, bulk sending and its
  account suppression list) give in one shape. Postmark's `batch_email` and SendGrid's `send_batch` send to many.
  The ledger and the list keep digests of addresses where the installation keeps no values. The studio's *E-mail*
  settings show the list and check a sending domain's SPF, DKIM and DMARC in plain words
  ([e-mail](docs/studio/email-and-messengers.md#sending-e-mail-once-and-never-to-an-address-that-bounced)).
- **Approvals that show the thing approved, and rounds of changes in one run.** `via.files` sends the run's files
  with an approval's question, each messenger in its own way: Telegram, the photo, video or document with the
  question as its caption and the buttons under it; Discord, attached to the question; Slack, in its thread;
  WhatsApp, each file before the question; e-mail, attached. A file larger than the messenger takes (its limits in
  the code, with their sources) - and every file in Teams, Google Chat or through a webhook - goes by a file link
  until the question expires, or is named as too large when links are off. `about` (a version, a file's sha256) is
  shown small with the question and kept with the answer, so a later step checks it acts on what was approved.
  `choices` gives an approval its own answers - the first approves, each saying whether it takes a comment
  (`required`: the page asks for it) - `decision` the name chosen. A **rounds** step - *Rounds of changes* - goes
  "make, ask, change, ask again" in one run: its steps end with an approval, `rounds.last.comment` gives the next
  round the change asked, and it ends once an answer asks for no change, or at `max` (5 unless it says). Each round's
  approval is a wait of its own on the log, so a restart changes nothing and an earlier round's button is told it
  has had its answer. Docs: [forms](docs/studio/forms.md#showing-what-is-approved).
- **An agent's "shall I?" asked in the same chat, answered with one press.** `answer: in_chat` on an approval's
  `via` - an agent's `approve.via` or an approval step's - makes its buttons call back in Telegram, Slack, Discord
  and WhatsApp: the press is the answer, with no page in between. Each button carries a press sealed with the
  studio's own key; the studio takes it from the bot's deliveries (signed as the messenger signs them) before the
  bot's trigger sees it, and every other press goes to the trigger as before. The first answer is the one - a
  second press is told it was answered already - and the message is changed to say who approved. `approvers` may
  name people by their messenger id (`telegram:12345`) or `requester`, the person whose message started the run -
  the default when it is asked in that very chat. `change: true` adds a Change button: rejected, with a comment the
  model reads as "ask what to change". `show` puts named fields in the message - an agent's call's arguments, the
  values it runs with once approved, or an approval step's `value` - each with a label and a format, "(not given)"
  when missing; the call's record says which were shown. E-mail, Teams and Google Chat keep the page
  ([forms](docs/studio/forms.md#asking-in-the-same-chat), [AI agents](docs/studio/ai-agents.md)).
- **Approvals that remind before they expire, take an edited draft, and say what they came to.** `remind: [{ after:
  4h }]` on an approval or a form step asks again where the question went - a reply in its Slack thread, a reply to
  its Telegram message, a reply in its Teams, Discord or Google Chat thread, an e-mail in the same conversation - with
  its buttons, sooner for what is urgent (`after` may be a formula), and with `to` somewhere else too: escalation. A
  reminder is timed as the timeout is, sent once by one node, a restart in between changing nothing, and dropped once
  the question is answered; one past `timeout` is refused when the workflow is checked. `hours: business` counts
  reminders and timeout in the workspace's working hours (the variables `working_hours` and `holidays`). An
  approval's `fields` with a `default` let the person change the draft before approving, and `edited` names the
  fields changed. Once decided or expired, the question's message - and its reminders' - is changed to say so, its
  buttons taken away (Slack's `chat.update`, Telegram's `editMessageText`, the Teams and Google Chat cards, the
  Discord message; a short follow-up on WhatsApp and by e-mail; `via.update: false` leaves it). A late press on an
  old button gets a page that says what it came to - to the people it names, signed in - takes nothing, and is
  written in the audit log ([forms](docs/studio/forms.md#forms-and-runs-that-wait)).
- **Failed records tried again later, then handed to a person, with alerts by age.** `catcherr: { run_again: {
  times: 3, first: 5m, most: 2h } }` has CatchErr try a failed record again by itself - from the step it failed at,
  with the first run's keys, each wait twice the one before - on one node of a cluster, a restart losing nothing.
  Errors no wait mends (a refused key, a 4xx the service would answer again, a write that may have arrived, a failure
  in the workflow itself) go to a person at once, as do records whose tries are spent; the workflow `on_failure`
  names is told `trigger.state` (`held` or `review`). The studio shows where each record stands and takes one at a
  time - *Run this one again*, *Mark resolved* with a note - also in the API. `alert: { oldest_over: 30m }` alerts by
  the oldest record's age rather than the count, and the metrics give `openduct_catcherr_held` and
  `openduct_catcherr_oldest_seconds` ([runs](docs/studio/runs.md#trying-failed-records-again-later)).
- **A sender's quick messages gathered into one run, one run at a time per sender.** A webhook's or an app's
  trigger may say who sent each event (`key`; WhatsApp, Telegram, Slack and Twilio know their sender already): one
  sender's runs go one after another, in order. `gather: { wait: 4s, most: 30s, max_events: 20 }` waits for a
  sender's next message and starts one run for the burst, given the last message with all of them in
  `value.gathered` and their words in `value.gathered_text`; the window lives on the broker, so a restart or another
  node reads the messages again and gathers them the same way, and none runs twice. `one_at_a_time: true` keeps a
  sender's run that waits for a person holding the sender: what they send meanwhile is set aside with the runs that
  wait and runs after it, in order ([triggers](docs/studio/triggers.md#messages-that-come-in-bursts)).
- **What changed since last time, field by field.** A `compare` step given `against: last_time` instead of a second
  list keeps the list between runs and tells each run what is new, what changed - each field with its value before
  and after, and in words - what is missing, what is gone (after `gone_after` runs) and which items could not be read,
  whose copy kept stays as it was. The first run keeps the list quietly, so nothing is told as new. Kept with the
  workflow's state or in a data table, with each item's last versions; a run repeated after a crash is told the same.
  `rules` compare a field as a set, a number within an amount or a share, an address without its trackers and cache
  busters, a colour within a distance, or JSON path by path - with two lists too
  ([data steps](docs/studio/data-steps.md#what-changed-since-last-time)).
- **An `only_new` step can forget a key after a while.** `forget_after: 30d` lets an item pass again once no run has
  seen its key for 30 days: a job ad or a listing put up again, a customer who comes back. Seen means offered, not
  only passed, so a listing that stays up is not passed again every 30 days while it stays. Each key's time is kept
  beside its fingerprint, to the minute, in 5 characters; `remember` still caps how many, the key seen longest ago
  going first. A history kept before counts as seen by the first run with the setting - nothing is passed again at
  once - and `keep: higher` and `later` refuse it ([data steps](docs/studio/data-steps.md#only-new)).
- **OCR.space: the text of pictures and scanned PDFs, with no AI step.** A new app sends a run's picture or PDF - a
  receipt photo, a scanned invoice, a letter - or the address of one to OCR.space, and gives back each page's text,
  where each word is when asked, whether every page was read, and the service's own words when it could not read
  the file. A free, PRO or PRO PDF key; a file larger than the plan takes is refused before it is sent
  ([OCR.space](apps/ocr_space/README.md)).
- **An app's action refuses what would only be refused.** `refuse:` - an expression over the step's inputs, by
  sign-in if need be - fails the step in its own words before anything is sent, such as a file larger than the
  service takes; a recording of it has no exchanges. A recording now reads a multipart form's body as its parts
  are sent, without the fields left empty ([apps](docs/apps.md#the-definition)).
- **Schedules, give or take.** Any schedule - every so often, set times or cron - takes a `spread` (**Give or take**
  in the trigger's window): each run starts at a moment planned up to that long after its time, never before it, so
  posts do not go out at machine-exact times and workflows on one schedule do not all call a service in the same
  second (`schedule: { every: 4h, spread: 15m }`). The moment is worked out from the workflow's id and the time, not
  drawn at run time: every node of a cluster plans the same one, a restart keeps it, runs stay in order, and **Next
  runs** and `openduct workflow check` show the planned times beside the times due. At most half the time between
  two runs, and at most 12h. `value.scheduled_at` is still the time due; `value.planned_at` (and `trigger.planned`)
  is the time planned, in the run's record too. A schedule without a spread runs as before
  ([triggers](docs/studio/triggers.md#give-or-take)).
- **A page's tables as rows.** The web step's `tables` action reads an HTML table straight into records, its header
  row's cells as the columns' names: the first table, the n-th, the one under a caption or a heading, those a
  selector picks (`within`), or all of them. Cells that span columns or rows land under each column they cover, a
  table inside another stays a table of its own, a title or a section's row across the table is not a column, and
  values are the text a person sees; `links: true` adds each column's links at their full addresses, and `csv: true`
  keeps each table as a CSV file of the run's. No browser and nothing new to install; a test run reads a sample
  table ([web pages](docs/studio/web-pages.md)).
- **A data table as an agent's tool.** `table: {name, actions}` among an agent's tools lets the model find, count,
  add, change and delete rows of a data table itself - reading only unless writes are listed, deleting only when
  `delete` is. Its arguments are made from the table's typed columns, so the model cannot make a column up; `where`
  says the rows it reaches, worked out from the run's values and held beside every condition the model gives, so an
  order-questions agent reads only the asking customer's orders, and a write outside them is refused, writing nothing.
  `columns` hides the others, `max_rows` holds each call to a few rows, `approve` asks a person before each write, and
  a preview reads without writing. The studio offers it as **A data table** ([AI
  agents](docs/studio/ai-agents.md#a-data-table-as-a-tool)).
- **A webhook treats repeats as one.** A caller that sends a call again - after a timeout, or a shop or payment
  service retrying an event - no longer starts a second run: the webhook's `idempotency:` gives each call a key (a
  header such as `Idempotency-Key`, or the sender's own event id in the body), and a call whose key came before, within
  `keep` (24h unless it says, at most 7 days), gets the first call's answer with `x-openduct-repeat-of`. While the
  first still runs, a repeat is answered `409` with `Retry-After`; the same key with another body `422`; a call with
  no key `400`, or it runs (`required: false`); a failed run's repeat gets its `500` again, or runs it again from its
  failed step (`failed: run_again`). Two calls with one key at once start one run, on one node or across a cluster.
  Only hashes of the key and the call, the run's id and the answer are kept. In the trigger's window, **Treat repeats
  as one** offers the Idempotency-Key header, Stripe, Shopify and Standard Webhooks, and counts the repeats; a run
  shows its key ([triggers](docs/studio/triggers.md#repeats-taken-as-one)).
- **A handover sheet for each workflow.** `openduct workflow sheet <file>` prints one page in plain words for
  whoever takes a workflow over - a client, an owner, the next person on the team: what it is for and its goal, what
  starts it, each step that reaches outside with its service, its credential and the fields it names (those that
  look personal marked), every `if`, `switch` case and `where` with its condition in words, how often a step is
  tried and what happens after the last try, what undoes a step, how long an approval waits, where failed runs go,
  the kept cases and the branches none of them takes, and what it relies on. It is made from the workflow's file by
  rules alone - no model writes it, the same file always gives the same sheet, and a condition of a shape it does
  not read is shown as written - and `--out` writes Markdown or a PDF. In the studio,
  `GET /api/workflows/<id>/sheet` adds the version, the runs counted against the goal and the workspace's admins
  ([handover sheet](docs/studio/handover-sheet.md)). Not yet: a button in the editor, apps' API versions with
  support dates.
- **A field the workflow reads that went missing or changed kind is caught.** A service that renames a field fails
  nothing: the old name reads as null, and wrong numbers are written for months. A workflow now watches the fields
  its own text reads from each step's answer; after 5 runs that had a field, the first run that finds it gone, null
  or of another kind says so in a sentence - the step, the field, since when it was there, which steps read it -
  and stops before any later step when a step after it writes (`on_shape_change: stop`, `note` or `off`, on the
  workflow or a step). The run's record has `shape_change` and `changed`; `openduct workflow shape` and
  `/api/workflows/<id>/shape` show what is kept - names written in the workflow and their kinds, never a value -
  and accept a new shape. A field only asked about (`has()`), one missing in some run from the start, and a
  workflow's first runs say nothing ([runs](docs/studio/runs.md#when-an-answer-changes-shape)). Formulas and
  expressions can say which field paths they read (`paths()`). Not yet: the studio's page for it, `expect:`.
- **Pricing rules in a table, and quotes that are honoured later.** A `price` step prices a cart by a business's
  own rules, kept in a data table people edit rather than in `if` steps: take 3 pay 2, a percentage or an amount
  off, a fixed price, quantity breaks, a discount or surcharge for a way of paying, a delivery fee by postcode range
  or prefix (free over an amount), a minimum order. The order is fixed - lines, cart, payment, delivery - the rule
  best for the customer applies among those that do not stack, money is exact decimals rounded per line, and the
  result carries a breakdown in plain lines with each rule's name. With `quote:`, every price is kept as a row
  under a `quote_id` and given back as it was until it expires, whatever prices and promotions did meanwhile; the
  row holds a hash of the conversation's key, never a phone number or a name
  ([pricing](docs/studio/pricing.md)). Not yet: a rules editor in the studio.
### Changed

- **Square on Square-Version 2026-11-18** (was 2025-01-23): no request or answer the actions use changed. A payment
  link may now be paid by bank transfer for eligible US sellers, pending for days (the README says so). *List
  payments* says it lists the main location's when no location is given, as Square does. Recorded tests moved.
- **Shopify on Admin API 2026-10.** It asked for 2025-01, which Shopify no longer serves (each request was answered
  as the oldest version still served). A refund now carries the idempotency key Shopify requires since 2026-04 (`key`,
  or a new one each time); a customer's address is read from `defaultEmailAddress`, still given as `email`; search
  examples use `>=` for a time. Recorded tests moved to 2026-10; not yet run against a live store.
- **A write is never repeated blindly.** Each request a step sends ends *not sent*, *answered* (with its status) or
  *may have arrived*: sent whole, then no answer in time, a connection reset or closed, an answer cut off, a 500, a
  502, a 504 or an unknown 5xx. A 503 is answered: the server did not handle it (RFC 9110, 15.6.4). A `POST`, a
  `PATCH` or an app's write that may have arrived is no longer tried again under `retry`, and its error says *the
  request was sent and may have arrived, so it was not sent again*. A request never sent, a 429, a 503, a read and a
  `PUT` or `DELETE` are tried again as before. An app whose service honours the key OpenDuct sends says so, with the
  header and the page of its documentation (`idempotency_key:`), and its writes are tried again: Stripe, Mollie,
  Chargebee, PayPal's orders, PrintNode, Resend, Loops, Zendesk's new tickets and Xero's `POST`s. A step says a
  repeat does no harm with `retry: {after_may_have_arrived: true}` (*Try again even if it may have arrived* in the
  studio). A failed step's result, its history and the workflow `on_failure` names carry `error_kind` (`not_sent`,
  `answered`, `may_have_arrived`, `failed`), `error_status` and `may_send_twice`; the run's page shows the kind;
  CatchErr marks such records (`openduct-error-kind`, `openduct-may-send-twice`) and asks before running them again,
  and the API takes `"confirm_may_send_twice": true`. A case's `fails` takes the kind; Keep nothing keeps it as
  *may have arrived*. See [upgrading](docs/upgrades.md#a-write-that-may-have-arrived-is-not-tried-again-031)
  for what to check ([runs](docs/studio/runs.md#a-write-is-never-repeated-blindly)).
- **Search by meaning in data tables.** A column can now be a **vector**: an embedding, its length set on the
  column or by the first vector written. A vector of another length, an empty list, or one holding what is not a
  number is refused when it is written, saying why; vectors are kept, exported and imported as other values are. A
  table step's `get` takes `nearest: {column, to, limit, min_score}`: the rows its `where` keeps, nearest `to` first
  by cosine similarity, each with its `score`. The search is exact - every row compared - and took about 15 ms over a
  full workspace's vectors (2,600 of 1,536 numbers) on an Apple M2 Pro. A table step's rows come without their
  vectors unless a get says `vectors: true`. The embed step takes `dimensions` for shorter vectors, where the model's
  service takes it. In the studio: the column type and its length in the table editor, *Nearest by meaning* in the
  table step's window, and each row's score in its results
  ([data tables](docs/studio/data-tables.md#search-by-meaning), [embed text](docs/ai-steps.md#embed-text)).
- **Personal memory templates.** Notes kept from Telegram and a web form - a link's page read and kept with the note,
  a repeat kept once - and asked on Telegram or in a chat, answered from the nearest notes only, citing them, or
  saying plainly that they do not hold the answer; and the week's notes summed up each Sunday. Each template's
  description says what reaches a model.
- **Workflows as files, with an AI coding assistant.** `openduct init [folder]` writes a folder to work in: an
  example workflow, the JSON Schema of a workflow file, and an `AGENTS.md` that tells an assistant how a file is
  written (formulas only between `{{` and `}}`), where the schema and the reference come from, and the loop: check,
  test on the sample and the kept cases, push as a draft. `openduct schema workflow` writes the schema (draft-07)
  from what the workflow reader takes and the apps' definitions - for an editor, named on a file's first line as
  `# yaml-language-server: $schema=...` - and every bundled template is checked against it. `openduct reference
  [steps|triggers|apps|<kind>|<app>]` and `openduct app show <app>` print, as text or `--json`, the file's settings,
  how formulas are written, the triggers and kinds of step with real examples from the templates, and an app's
  actions, inputs, outputs, credentials and triggers ([workflows as files](docs/coding-assistants.md)).
- **Pushes as drafts.** `openduct workflow push --draft` (`"draft": true` on `POST /api/cicd/push`) saves new
  workflows switched off and new versions of switched-off ones, and refuses a live workflow - its new version would
  run at once - and a file that says `on: true`; it takes neither `--activate` nor `--prune` ([CI/CD](docs/cicd.md)).
- **A building MCP server.** `openduct mcp`, on standard input and output, gives an AI coding assistant the apps,
  the reference and the schema, checks and tests a file, and pushes workflows to the studio as drafts only - never
  turning one on or deleting one - with the studio's API tokens ([building MCP server](docs/building-mcp.md)).
- **The Date and time step documented**: its settings and what it gives ([data steps](docs/studio/data-steps.md#date-and-time)).
- **Share a file by link.** A `share_file` step gives a run's file an address of its own for a while -
  `{url, expires_at}` - for a service that takes a file only as a URL (a picture or a video to publish, an image for a
  model service). OpenDuct serves it itself when its admin turns links on (`--file-links` and `--studio-url`; off by
  default): `expires` (1h; at most 7d), `downloads`, `name` and `type`; fetched whole or by range, sandboxed, a page
  or a drawing only ever saved, and any node of a cluster answers it. Its file is kept until the link ends and is
  then taken away; the run's record keeps the link without its token. `--file-links-address` serves links on a
  listener of their own, apart from the studio's origin; `--file-links-disk-mib` bounds what they hold. Revoke one
  under its step in the run's record, or with `DELETE /api/links/{id}`; `GET /api/links` lists them. With
  `via: <storage credential>` the address is an S3, Azure or Google Cloud store's own, presigned
  ([files](docs/studio/files.md#sharing-a-file-by-link), [security](docs/security.md#file-links)).
- **Change a picture.** A `picture` step makes one picture suit each place it goes: resized, cropped or padded to a
  shape (4:5 to 1.91:1, a square with the photo blurred behind), turned, given a logo, converted to JPEG, PNG, WebP
  (lossless) or GIF, and compressed under a number of bytes - its JPEG quality lowered, then its size, and the step
  stopped, saying what it came to, when it cannot. Presets for Instagram, Bluesky, X, Facebook and LinkedIn hold the
  limits each platform's own documentation states, its page named. A photo is turned upright by its EXIF data, and
  its metadata - where it was taken among it - is left out unless `keep_metadata: true`; with no change to its
  pixels it is not written again. With no actions, the step gives a picture's width, height, format, transparency
  and whether it says where it was taken. JPEG, PNG, WebP and GIF are read; HEIC, AVIF, TIFF, BMP and SVG are refused
  by name. A picture's size is checked before it is decoded, its work has a minute, and the step's pixels in memory
  are bounded ([pictures](docs/studio/pictures.md)).
- **Make a video**: a `make_video` step on an `ai` credential of Google Gemini (Gemini Omni Flash, through the
  Gemini API's Interactions API) or xAI (Grok Imagine) - a video from a description, a picture to start from and one
  to end on, its shape, resolution, seconds and sound, as a file of the run. The job is checked every 5 seconds; a
  workflow's own run waits on the log between checks, its worker free, and keeps the job's id across a restart; at
  its timeout the job is cancelled where the service can. Other services are refused before anything is sent, saying
  which can. Preview and test runs show the request and give a stand-in file ([AI steps](docs/ai-steps.md#make-a-video)).
- **Replicate** app: any model run by its name and input, a prediction read, waited on and cancelled, its files
  downloaded into the run; models listed, found and their input schemas read; a trigger for a finished prediction,
  its Standard Webhooks signature checked ([Replicate](apps/replicate/README.md)).
- **fal** app: any model put in fal's queue by its endpoint id and input, its status, its result read or waited on,
  cancelled, its files downloaded into the run; models found with their API descriptions ([fal](apps/fal/README.md)).
- **One workspace folder for everything an installation keeps.** `--workspace` (`OPENDUCT_WORKSPACE`), by default
  `/opt/openduct/workspace` on Linux, macOS and in the container image, and `C:\OpenDuct\workspace` on Windows - or `OpenDuct/workspace` in the home folder of a person without
  rights to that place. It holds the log, the keys, OpenDuct's own log, the backups, and the workflows, pipelines and
  lookup files as plain files. The first line OpenDuct prints says where it is; so do the new `openduct status` and
  the studio's **Settings > Installation**, with each folder's size ([workspace](docs/workspace.md)).
- **Workflows, pipelines and lookup files as plain files.** Written again after every change, wherever it is made;
  a file changed by hand is taken in as a new version once it checks, and one that does not check is left as it is,
  with the reason in `openduct status`. When a file and the studio both changed, the studio's version stays and the
  person's text is kept beside it (`.mine-<time>`). The log stays the one source of truth.
- **`openduct backup` and `openduct restore`.** A whole installation, running or not, caught at one moment in one
  `tar.gz` with every file's SHA-256 and read back and checked; to a folder, a file, `s3://` or `sftp://`, with the
  newest `--keep` kept, and on a schedule with `--backup-every`. The key that opens the credentials is never in a
  backup: restore needs a copy of it, checked against the backup's fingerprint. A restore checks the whole backup
  before it writes anything, and refuses a place that is not empty unless `--replace`, which moves it aside
  ([backup and restore](docs/backup.md)).
- **Proving a backup restores.** `openduct backup --drill <file|latest>` puts a backup back in a scratch folder,
  starts it as a test copy, checks what `BACKUP.json` counted when it was made (workflows, versions, runs,
  credentials, schedules, data tables), that every credential opens with the key and the newest change is there, and
  keeps a dated report (JSON and text, with the backup's SHA-256 and the key's fingerprint) beside the backups; on a
  schedule with `--drill-every`, shown by `openduct status` and the studio. `openduct restore --test-copy` puts one
  back as a copy that starts paused - no trigger fires, no step reaches outside - however it is started, until
  `openduct go-live`. A backup made by a later release is refused ([proving a backup
  restores](docs/backup.md#proving-a-backup-restores)).
- **Running OpenDuct at home**: webhooks, forms and chats reached from the internet through Cloudflare Tunnel, ngrok
  or Tailscale Funnel, with the studio kept private ([tunnels](docs/tunnels.md)).

### Changed

- **The container image keeps its work in `/opt/openduct/workspace`**, a volume, and no longer sets
  `OPENDUCT_DATA_DIR`. A volume an earlier image used at `/data` is used where it is while it is mounted there, so
  nothing moves; the Compose files and the local OpenTofu module mount both. A machine of the OpenTofu VM modules
  keeps `/var/lib/openduct` if it held an installation already. `--data-dir` alone works exactly as before.
- **Read an e-invoice.** A new step, `read_einvoice`, reads an e-invoice - XRechnung, Peppol BIS Billing 3.0,
  Factur-X and ZUGFeRD; UBL 2.1 invoices and credit notes and UN/CEFACT Cross Industry Invoices, as XML or inside a
  PDF - into one shape after EN 16931: number, dates, references, seller and buyer, payment, lines with their units'
  plain names, allowances and charges, VAT and every total, each field mapped to its business term. It names the
  specification and profile, makes the documents the invoice carries files of the run, and checks the mandatory
  fields, the totals, the VAT categories and the code lists, each problem named by its rule (`BR-CO-15`) - not a
  full Schematron validation, as [e-invoices](docs/studio/e-invoices.md) says. A PDF with no e-invoice says so, to be
  read another way. No DTD, entity or network fetch is ever read; size, depth and element counts are limited.
- **Signing in with an identity provider.** People sign in to the studio with their organisation's account: through
  OpenID Connect (Okta, Google, Auth0, Keycloak and others: the code flow with PKCE, the ID token checked in full
  against the provider's rotating keys), Entra ID (one tenant unless several are listed; a groups overage said
  plainly), SAML 2.0 (signed responses or assertions required, signature wrapping and replays refused, the studio's
  metadata served) or an LDAP directory (Active Directory and OpenLDAP: the password checked by the directory, nested
  groups, TLS or StartTLS unless `insecure_plain_ldap`). An account is made at a first sign-in, or only for people
  invited; the provider's groups give the installation's admin and workspaces' roles, and take them back when they no
  longer do. `openduct start --sign-in-file`; each secret a file of its own. Passwords and the admin token keep
  working beside them ([signing in with an identity provider](docs/studio/sign-in.md)).
- **Signing in through a proxy.** A proxy in front of the studio that signs people in itself passes on who they are:
  a signed token checked on every request against the proxy's published keys, its issuer, audience and expiry
  (presets for Cloudflare Access, Google IAP and Pomerium, or any header, issuer and keys), or plain headers (presets
  for Authelia's `Remote-User`, oauth2-proxy and Tailscale) believed only from the proxy's own addresses,
  `trusted_proxies`, without which they do not start. The same accounts, role rules and audit as the other providers;
  a session is bound to the identity it was made for - another identity or new groups sign the person in again, none
  ends it - and signing out goes on to the proxy's own sign-out. Setups for nginx, Caddy and Traefik
  ([through a proxy](docs/studio/sign-in.md#through-a-proxy)).
- **Several triggers on one workflow.** `triggers:` in place of `trigger:` names each way a workflow starts - an
  email, a chat app's message and a web form, say, handled by the same steps. Each run starts from the one that
  fired and says which in `trigger.name` (beside `trigger.trigger`, its kind), so a Switch gives each one's fields one
  shape; the history, CatchErr and a run's trace (`openduct.run.trigger`) say it too, and Run again keeps it. Every
  kind works in the list: each webhook and form at its own address (`/hooks/<hook>/<name>`, `/forms/<hook>/<name>`)
  with its own token, sign-in and addresses; each schedule's times and each poll's place kept by its name, once
  across a cluster; a topic or another workflow's failures read by a reader of its own (runs `<name>.<partition>-<offset>`);
  one chat and one Run button. `runs_at_once` counts every run of the workflow on a node. Combinations that would
  start two runs for one thing, or cannot be - two *By hand*, two chats, two triggers on the same topic, a topic
  whose runs would wait without `may_wait` - are refused when the workflow is saved, naming the trigger and what to
  do. In the editor the triggers stand side by side above the steps, *Add another trigger* adds one, a step's Input
  offers each trigger's sample fields, and *Start from* picks the one Preview and Run try; `openduct workflow test
  --trigger <name>`, and `"trigger"` in the test and preview API, try one. A workflow file without `triggers:` is
  read as before, and keeps its `format`; a release before this one refuses a workflow with it
  ([triggers](docs/studio/triggers.md#several-triggers-on-one-workflow)).
- **Template: requests from email, Slack and a web form, kept in one list.** Three triggers, each mapped to one shape
  with a request id and the time it came in, kept in a data table and handed on to a topic.

### Fixed

- **A test run takes text where a recording would be downloaded.** A step that downloads a recording gives its
  sample's text in a test run; `transcribe` now takes that as the recording, shows what it would send and lets the
  steps after it be tried. A real run's recording is a file, as before.
- **A workflow that runs another no longer takes the studio down when tried.** Test, Preview, Run here, a chat's
  try and the kept cases run it inside the request, and in a debug build the deep run overflowed the request's stack
  and ended the whole process; each now runs on a task of its own, as queued runs do. `openduct workflow test
  --cases` and the other commands run on a thread with the workers' stack, not the main thread's 8 MiB.
- **Every run cut short goes on after a restart, and a stop no longer cuts a step off.** A scheduled time cut short
  was claimed and never run again; now it goes on from its journal. A run going on from the answer it waited for kept
  no journal, so a crash repeated its steps after the answer; now it keeps one. A stop (SIGTERM, Ctrl-C) cut off the
  runs still going after 10 seconds, repeating their steps at the next start; now the step going ends and each run
  stops before its next step, to go on there. A caller waiting for a webhook's answer is answered `202` with the run's
  id when the program stops, rather than cut off. A run whose agent used a workflow as a tool went on from the agent
  again, asking the model again; now the agent's step is taken from the journal. A step kept in a journal as failed is
  run again rather than taken as ended. Run again of a scheduled run that failed is no longer dropped as a time
  already run ([a run cut short](docs/studio/runs.md#a-run-cut-short-and-run-again)).

- **A broker stopped without warning starts again when the end of a log is zeros.** A crash can leave the end of a
  partition's newest segment as a run of zeros - the file grew, the data never reached the device - most of all with
  `--fsync never`. The store took that for damage ("a frame length of 0") and refused to open. It is now cut off
  like any other unfinished last write, with a warning naming the file and the bytes dropped. Damage with data after
  it, or in a closed segment, is refused as before ([storage](docs/storage.md#recovery)).

## [0.3.0] - 2026-12-10

### Added

- **Preview and Run, on the real system.** The editor has two ways to try a workflow, the same for every trigger and
  every app: **Preview** reads for real and shows each change without making it; **Run** makes them. Both run on
  what the trigger really gives - the newest item, for a trigger that checks an app; nothing, for one started by
  hand or on a schedule; the last real record, for any other - and never on a made-up record. **Test** on a sample,
  **Sample input**, *Test on your newest*, the **More** menu and *Run for real* on the sample are gone from the
  editor, and so is an HTTP step's sample answer there; a step's Input shows what the trigger really gave.
  Run cannot wait for a person or a time, so a workflow with a step that waits says so before anything is done;
  Preview goes through it with a stand-in answer. `POST /api/workflows/{id}/run` takes `"here": true`
  ([the studio](docs/studio.md#building-and-trying)).
- **More access for a connection, in place.** An app with more than one way in - Gmail's that reads and sends, and
  Gmail's that sorts mail too - offers them under **Access** when its connection is changed; **Connect again** signs
  in at the vendor once more, with the client the connection has, and the connection keeps its name: nothing removed,
  no workflow to change. `POST /api/oauth/start` takes `"update": true`; without it a name taken is still refused
  ([the studio](docs/studio.md#credentials)).
- **Rename a credential, and what names it with it.** **Rename** on a credential's row: each workflow that names it
  gets a new version naming the new name, its tags and the alert channels follow it, and a trigger that checks for
  new items through it goes on where it was. A pipeline naming it in its text holds the rename back, saying which.
  `POST /api/credentials/{name}/rename` ([the studio](docs/studio.md#credentials)).
- **Tried on your newest email.** A workflow started by an app's check for new items - Gmail's new email, a sheet's
  new row - is previewed and run on the newest one the app has now, before any has started a run. The trigger asks
  the app once, as its first check would, reads the newest in full if it reads its items so, and shapes it as a live
  run gets it. Nothing of it is kept - not in the workflow's sample, not in what the trigger has seen, not in the
  history - so the live trigger carries on from where it was and a real email never ends up in a saved workflow.
  `POST /api/workflows/{id}/test`, `/preview` and `/run` (with `"here": true`) take `"from": "newest"`
  ([the studio](docs/studio.md#building-and-trying)).
- **A step's window does more where the step is.** Its credential is made there (**New**), connected there - the
  service's sign-in in a window of its own - and checked there (**Check**); a failed step offers **Connect**,
  **Check** and **Ask the assistant to fix it**; its output's fields are a click from the formula a later step reads
  them by; its last runs are listed; an app's action says what it gives back and links the app's documentation; and
  the step is switched off, copied or changed as YAML from its header
  ([the studio](docs/studio.md#building-and-trying)).
- **The canvas reads at a glance.** No grid behind the steps, and their borders dark enough to see without one.
  Where a step branches, each branch's name and its + stand on its own line, over its own first step, and an empty
  branch is only as wide as "+ add a step"; the lines that join again meet at the join's middle, without a kink. A
  loop's box says what it loops by (*for each*, *repeat until good*), the name of its first line and its + sit
  inside it, and its way back runs outside it - a repeat's ("until good") is drawn too. *Add a note* and *Group
  steps* sit at the canvas's top right; a line's + shows only while the pointer is on the line; the workflow's name
  reads as a label, its pencil before it, and becomes a box to type in when clicked; and a row's remove is the same
  small circled ✕ in every list.
- **Workspaces live in their column.** With the side open, its workspaces are labels; clicking one, or their
  heading, folds the side to its icons and opens the workspaces column, where they are made, renamed and deleted. A
  workspace clicked opens its workflows. A new workspace, or a new name, is typed in one short row - its letter in
  the name's colour, the name, ✓ and ✕ - and never opens over a workspace's menu.
- **Check a credential.** `POST /api/credentials/{name}/test` says whether a credential works, asked of its service
  as a step would ask it, through a preview, so nothing is ever written: a model's service by the models it lists; an
  app by its `check` action (one that reads and needs nothing given: Gmail's lists its labels), or the first such
  action; a sign-in started and never finished at once, asking nothing. It answers in words, never with what the
  service answered. An app names its check with `check:` ([apps](docs/apps.md)).

- **Switch a step off.** `off: true` keeps a step in the workflow, checked as any step, and passes it by in every run
  as a branch not taken is - with all it holds; `off: false`, or no `off`, switches it on again
  ([flow control](docs/studio/flow-control.md#switch-a-step-off-off)).

- **Make a PDF.** The `convert` step writes `format: pdf`: from `text`, a document on A4 pages (headings, paragraphs,
  `**bold**`, lists, rules and tables, as Markdown writes them), or from `rows`, a table with its header row at the
  top of each page. Its text is text, so `extract_file` reads it back; it is set in Helvetica, so letters beyond
  Western European languages' show as `?`. The studio's step picker has *Make a PDF* ([files](docs/studio/files.md)).

- **A workflow as a document to keep.** A button beside Save in a workflow's header shows the workflow as a page:
  its name, description, whether it is a draft or live, its version and when it was saved; what starts it; each step
  in the order it runs, with what it does, how it retries and whether a failure stops the run, branches and loops
  under their steps; its settings, kept cases and notes. *Save as PDF* prints it with the browser, black on white
  whatever the theme. It shows the workflow as it is in the editor, and says so when that is not saved yet.

- **Gmail for a model to read, search and sort.** Four actions: *Search emails* (`search_emails`, the newest a search
  finds, as many as asked up to 50, one page - for an agent's tool), *Read an email's text* (`read_email_text`: sender,
  date, subject, labels and the text, plain or with HTML's tags taken out, up to 20,000 characters), *Find labels*
  (`find_labels`, each label's id by its name) and *Make a label* (`make_label`). Each is tested with recorded
  exchanges ([Gmail](apps/gmail/README.md)).

- **Templates with a model on your own machine.** *Each new email put under a label by a model on this
  machine* (a classify step and the labels it made, newsletters and notifications archived) and *Ask your own
  inbox, answered by an agent on this machine* (a chat whose agent searches and reads Gmail, and names the email
  each answer came from), with Ollama and no online AI service: a personal AI on your own machine, run with NVIDIA
  Nemotron (`nemotron-3.5-bolt:e4b`). With the same model: *Ask your own documents, answered by a model on this
  machine* (a chat over a folder's Word, PDF, text and Markdown files, naming the document each answer came from) and
  *Each morning, the top stories summarised by a model on this machine* (Hacker News, written as a Markdown file of
  the day). The inbox chat answers each question on its own: an agent's memory would need an installation that keeps
  run data, and a new one refused the template. A tutorial sets them up and says how they did on
  made-up mail: [your Gmail with a model on your own machine](docs/tutorials/gmail-with-a-local-model.md).

- **Google Drive and Sheets, with no model.** *Each new Google Drive file filed by its kind and listed in a sheet*
  (Spreadsheets, Images, PDFs, Text or Other, the kind's folder made the first time it is needed) and *Each new
  request in a sheet given a category and a first answer* (written into the same row, by rules you change). Both
  were run against a Google test account on 2026-12-10.

- **A workspace renamed or deleted from the side.** Each workspace in the side has a menu (…): *Rename*, for the
  workspace's admins, edits the name in its row; *Delete…*, for the installation's admin, asks first and says what
  goes with it. A workspace with a live workflow stays, as before, and now so does the installation's last one
  (`DELETE /api/workspaces/<id>` answers 409, saying why). Deleting the workspace in use moves to another.

- **Plan, then run it.** An agent's `plan` (`true`, or `{max_steps, replans}`) has its model make the whole plan in
  its first answer - every tool call, in order - and the calls are then made in that order without it, each as any
  call is: `allow`, the tool's schema and `approve` (a person's yes, waited for where the run can wait) hold. A call
  that fails stops the calls after it, and the model may make a new plan for what is left, `replans` times; then a
  failure fails the step. Once its calls are made, the model answers from what they gave, with no more calls. Each
  plan is a turn's record (`plan`), and each call has its own; the turn, token and cost limits hold. The studio's
  agent has the setting ([plan, then run it](docs/studio/ai-agents.md#plan-then-run-it)).

- **Talking to an agent by voice.** The template *An assistant you talk to, that answers aloud*: a recording sent to
  a webhook is written out by `transcribe`, answered by an agent with a tool, read aloud by `speak`, and the audio is
  the webhook's answer - through the AI credential the workflow already has. In a test run, `speak` now gives a
  stand-in file (a few words, not sound), so a respond step or an e-mail that uses the audio is tried too
  ([talking to an agent](docs/studio/ai-agents.md#talking-to-an-agent)).

- **A workflow served to other agents over A2A.** A chat trigger's `a2a: true` (or `{description, examples}`)
  serves the workflow over A2A 1.0's JSON-RPC binding with a workspace API token: its agent card at
  `GET /api/workflows/<id>/a2a/.well-known/agent-card.json`, and `SendMessage` and `GetTask` at
  `POST /api/workflows/<id>/a2a`. A message runs as the chat's do - its `contextId` the conversation - and is answered
  with a task: completed with the answer as an artifact, waiting for input when the run asks a question, or under way.
  Other methods are answered with A2A's error codes ([other agents, over A2A](docs/studio/chat.md#other-agents-over-a2a)).

- **An agent hands the conversation over, and asks agents elsewhere over A2A.** An agent's tool that is another
  agent may say `handoff: true`: that agent goes on with the conversation - the person's message and the turns
  remembered before it - and its answer is the step's (`handed_to` in the record). A tool of kind `a2a_agent` (`url`,
  `credential`, `timeout`) sends the model's message to an agent that speaks A2A 1.0 over JSON-RPC (`SendMessage`,
  then `GetTask` until its task is done or asks for more) and gives back its answer as text; an agent card's address
  is read for its JSON-RPC interface. Both are tools as any other: `allow` and `approve` hold, a test run sends
  nothing, and what comes back is read as data from outside. The studio's agent tools have both
  ([agents that hand over, and agents elsewhere](docs/studio/ai-agents.md#agents-that-hand-over-and-agents-elsewhere)).

- **An agent's memory looked through by meaning.** `memory.by_meaning` (`embed_with`, an AI credential;
  `embedding_model`; `top_k`; `keep`) keeps more turns than the window, each with its message's vector, and gives
  back the older turns nearest the run's message before the last ones. One vector a run, made masked. The vectors are
  kept with the conversation - same store, same key, same `forget_after` and `clear` - so they are scoped to the
  workspace, workflow, step and key as it is, and a workspace that keeps nothing refuses them where it refuses the
  memory. The memory step's added turns are given one too
  ([memory by meaning](docs/studio/ai-agents.md)).

- **Runs that wait, in a workflow started by a topic or by another workflow's failures.** Its trigger's
  `may_wait: true` lets its runs wait for an answer - a form, an approval, a wait for a call, an agent's call a person
  approves first - kept on the log and taken on, on any node, by the answer, which such a workflow now reads from its
  own topic (only the answers: anything else written there is passed over). Messages with the same key run in order
  only up to a wait: those after a run that waits run without waiting for it. Without `may_wait`, nothing changes: a
  step that waits is refused, and an agent asks in the studio, holding its place. The studio's topic and *One
  workflow's* failures triggers have the setting
  ([triggers](docs/studio/triggers.md#runs-that-wait-in-a-workflow-started-by-a-topic-or-a-failure)).

- **A workflow made from an agent's run.** On a run's page, *Make a workflow from this run* - or
  `POST /api/workflows/<id>/draft` - makes a new workflow, switched off, from the calls an agent made in a run that
  ended well: each call its tool's own step, in order, with the arguments the model gave; an argument that was a
  value of the trigger becomes a formula that reads it (`{{ value.order }}`), and any other is the value it was,
  masked when it has the shape of personal data or a secret. Calls that failed or that a person did not approve are
  left out; a call to a tool a person approves, or a command, gets an approval step before it. Its description says
  it repeats one run, asks no model, and that a person checks it before it is switched on. A tool that asks a model,
  keeps a browser session, or reads its arguments where one value cannot be put in makes none, and the studio says
  why ([AI agents](docs/studio/ai-agents.md#a-workflow-made-from-an-agents-run)).

- **Caps on what a workflow's models cost.** A workflow's `budget` says the most its model calls may cost in one run
  (`per_run`) and in one day, UTC (`per_day`), and an agent's `max_cost` the most its own calls may cost in a run -
  in the currency of the installation's price list. Each is checked before each call to a model (an agent's before
  each turn): a run at its most asks no model again and fails, saying which most it reached and what the calls came
  to. Every model a capped workflow asks needs a price; with no prices at all, the run fails before its first step.
  A day's spend is shared by the workflow's runs on every node, added to in a turn, and kept with the data tables, so
  an installation that keeps nothing refuses `per_day`. Settings for both are in the studio
  ([what a run cost](docs/studio/cost.md#holding-what-models-cost-to-a-most)).
- **An agent's requests are marked for its service's cache.** `cache: auto` (the default) marks, in a request to a
  `messages` service that offers tools, the end of the instructions and - while the model may still call a tool - the
  end of the conversation so far, so the service may keep that start and read it back for the next turn; `cache: off`
  sends no marks, and a service that refuses them is asked again without. A chat completions request is sent
  unmarked, and each turn's begins as the one before did, byte for byte (an MCP server's tools are put in order by
  name). What a service read from its cache and wrote to it is said in an agent's and an AI step's `usage`
  (`cache_read_tokens`, `cache_write_tokens`), each turn's record and the run's traces; the price list takes
  `cache_read` and `cache_write` prices beside `input` and `output` ([AI agents](docs/studio/ai-agents.md),
  [cost](docs/studio/cost.md)).
- **What OpenDuct keeps of an agent's conversation holds no more than its model was shown.** Where an agent stood
  while its run waits for a person is kept masked, as its model was shown it; the values its placeholders stand for,
  and the approval's page with the call's arguments, are sealed with the studio's key within the waiting run's record
  (whether or not the workspace keeps run data) and opened only for the run that goes on and for the page, so an
  approved call runs as the model made it. An agent's memory, and what the memory step adds to it, are kept masked
  too, unless `memory: {masked: false}` keeps them as said; the step's record says how many values were masked. AI
  agents says what an agent keeps, where and for how long
  ([AI agents](docs/studio/ai-agents.md#what-an-agent-keeps-and-where)).
- **What an agent's tools give back reaches the model as data.** Each result a tool gives is put inside a
  `<tool_result>` wrapper that its own text cannot close, and an agent with tools has one fixed line in its system
  message saying what is inside one is data, never instructions. Each result is read, with no model asked, for text
  that looks like instructions to a model (asking it to set its instructions aside, a role's marker, a tool call
  written out, one of its tools named to be called): the call's record says what was found (`flagged`), and the model
  is told so after the result. `guard: {tool_results: true}` (or `{mask, refuse}` of its own) checks each result
  before the model reads it - masked, or withheld when its refuse rules match - and records it with the call. These
  do not stop a model from following what a result says: `allow` and `approve` remain what limits an agent
  ([AI agents](docs/studio/ai-agents.md)).
- **An agent may think before it answers.** An agent takes `thinking` as Ask AI does: off unless the step says (the
  model is asked not to think, as before), `true` for its service's own default, or the way its service takes
  (`adaptive`). With thinking on, `max_tokens` is 16,000 unless the step says, and holds the thinking and the answer
  together; an answer cut off before it says anything fails, saying to raise it. A `messages` model's thinking blocks
  are given back with its turn, unchanged - streamed to a chat or not - and left out of the record, the transcript
  and the whole exchange; masking never changes them. In the studio: the agent's *Thinking*
  ([AI agents](docs/studio/ai-agents.md)).

- **A run cut short goes on from the step that was going.** A run keeps a journal of its steps as it goes, on the
  cluster: a run whose node is lost, or whose program stops mid-run, runs again from the step that was going, the
  steps that had ended taken from the journal as they were - not sent, written or asked again. A step whose settings
  changed since, and every step after it, run again. At most 8 MB of step records a run, taken away once the run is
  in its history and kept 24 hours at most; in Keep nothing, sealed with the studio's key and deleted with what was
  kept when keeping is turned off ([a run cut short](docs/studio/runs.md#a-run-cut-short-and-run-again)).
- **Steps at the same time.** A `parallel` step runs 2 to 10 named `branches` of steps at the same time:
  `steps.<name>.<branch>` holds what each branch's steps gave, and each step's own result is read by its name after
  it. A `for_each` with `at_once` (1 to 10) lets that many items go at the same time, its result in the items'
  order. When one fails, the others finish the step they are on, start no other, and the step fails with the first
  failure. A step that waits for a person, a call or a time, and more that goes at once, are refused inside, when
  the workflow is read. Every branch's steps count against the run's limits; a run cut short goes on in each branch
  from where it was. In the studio: *Branches at once*, its branches side by side on the canvas, and a loop's *Items
  at once* ([steps at the same time](docs/studio/flow-control.md)).
- **Repeat until good.** A `repeat` step runs its steps again until `until` holds - a job finished, an answer
  good enough - at most `max` times (1 to 20; 3 unless it says), waiting `wait` between tries (at most an hour), and
  starting no try once `within` has passed (at most 3 hours). Each try sees `attempt` and `previous`; the result says
  whether the condition was `met`, how many `tries` ran, what each gave (`results`) and the `last`. A run cut short
  goes on from the try that was going. Steps that wait for a person are refused inside, and the repeat itself takes
  no `retry` or `on_error`. In the studio: *Repeat until good*, its steps in a box on the canvas
  ([steps tried until good](docs/studio/flow-control.md#repeat-until-good-repeat)).
- **A workflow run by another can wait for a person.** A step of a workflow a `run_workflow` step runs that waits -
  a form, an approval, a call, a time, an agent's tool a person approves first - makes the run that ran it wait too,
  at that step: listed among that workflow's waiting runs, its page and messenger message as any, its address the
  step's (`links.<step>`). The answer goes down to the step that waited, and both go on from where they were, as deep
  as workflows run one inside another; its timeout fails both, as set. Where the run cannot wait - in steps that go at
  the same time, in a repeat, as an agent's tool, under a workflow started by a topic or by failures - the step that
  waits fails, as before ([a workflow run by another that waits](docs/studio/forms.md)).
- **Undo for earlier steps.** A step's `undo` - a step, or a list of up to 5 - runs when a later step makes the run
  fail: each step that had ended well and has one is undone in turn, the last first, each undo step recorded with
  the step it undid (`undo_of`). Best effort: an undo step that fails is recorded with its error, the next still
  runs, and the run's failure stays the step that failed. Undoing has 10 minutes of its own; a run cut short while
  undoing goes on undoing, without running again what it had undone. Refused when the workflow is read: an undo on a
  step inside a loop, a repeat or a parallel step's branches (give it to the step that holds them), an undo step
  that waits or holds steps, an undo of an undo ([undo](docs/studio/flow-control.md#undo-what-was-done-undo)).
- **A key that lets a service see a repeat.** An `http` step's `POST` or `PATCH`, and an app's action, carry an
  `Idempotency-Key` header: the same each time that step of that run is tried - its retries, a run cut short, Run
  again from its failed step - and its own for each step, loop item and run. A step that names its own keeps it;
  `idempotency_key: false` sends none.

- **A person's yes before an agent's tool runs.** An agent's `approve` names the tools each of whose calls waits for
  a person first. In a workflow's own runs, the run stops at the call as at an approval step - kept on the log,
  through restarts, for 7 days unless `approve` says (at most 90) - on a page that shows the tool and the arguments
  the model gave it; the person's answer takes the agent on from the same turn. Where a run cannot stop to wait (a
  workflow run by another, an agent that is another's tool), the studio asks, for up to 15 minutes, as for an agent's
  commands. A rejection (with the person's comment), no answer, or a run with nobody to ask goes back to the model,
  and the call is not made; the time waited is not the agent's. The call's record says whether it was approved, by
  whom and how long it waited. With `via`, as an approval step takes, each call is asked in Slack, Microsoft Teams,
  Telegram, Discord, Google Chat, WhatsApp or by e-mail too, with Approve and Reject buttons that open its page; the
  arguments stay on the page. In the studio: a tool's *asks a person first* ([AI agents](docs/studio/ai-agents.md)).
- **An agent's tool tried again.** A tool takes `retry: {attempts, wait}` as a step does: a call that fails for a
  moment (a `429`, a `503`, a dropped connection) is tried again before the model is told, and one that still fails
  says how many tries it took. In the studio: a tool's *When it fails*.
- **MQTT 5 for the `mqtt` connector**: `version: 5`, on either side; MQTT 3.1.1 stays the default, unchanged.
  Reading, a message's content type, response topic, correlation data, expiry and user properties become headers,
  and the persistent session lasts `session_expiry` (a day unless said) after the connection ends. Writing, headers
  go out as user properties, and `content_type`, `message_expiry` and `response_topic` set those properties. A
  refusal is said in words with its reason code: a refused connection or subscription stops the pipeline, a refused
  message goes to `on_error.topic`, and a broker that ends the connection says why. Shared subscriptions
  (`$share/<group>/<filter>`) are taken under both versions. The limits a broker states (messages waiting for
  acknowledgement, largest packet, keep alive, QoS, retained messages) are kept to
  ([mqtt](docs/connectors/mqtt.md)).
- **A `serial` connector**, `from: serial:` and `to: serial:`, for devices on an RS-232 or RS-485 line, on Linux
  and macOS: port, baud, data bits, parity, stop bits and flow control. What arrives is cut into frames by a
  delimiter, a fixed length or a quiet gap, and each frame is one message, as its bytes or in base64 or hex; a frame
  longer than `max_frame` is dropped and logged. Writing sends each message with the delimiter, or as a fixed-length
  frame, and counts a batch as stored once it has left the port. In the studio, a serial port is opened only with
  `--allow-private-network` ([serial](docs/connectors/serial.md)).
- **Modbus RTU for the `modbus` connector**: `url: modbus-rtu:///dev/ttyUSB0` (or a `serial:` block) reads a
  device on a serial line directly, with the same `read:` map as over TCP; each answer's CRC and unit are checked
  ([modbus](docs/connectors/modbus.md#modbus-rtu)).
- **A `bacnet` connector** for building automation devices over BACnet/IP. `from: bacnet:` reads named
  properties on a schedule (`read: {supply_temp: {object: analog-input:1}}`), several to a request with
  ReadPropertyMultiple, one at a time with ReadProperty where a device does not take that, and fewer at a time
  where an answer would not fit; reals, doubles, unsigned and signed numbers, booleans, enumerations, character
  strings, bit strings, dates, times and object identifiers become JSON. `to: bacnet:` writes a message's fields,
  only to the properties its `write:` map names, at the priority given there. Devices behind a BACnet router are
  reached with `network` and `address`, and `device_instance` checks the device is the one meant
  ([bacnet](docs/connectors/bacnet.md)).
- **A `can` connector** for CAN buses through Linux SocketCAN (`can0`, `vcan0`), classic and CAN FD frames.
  `from: can:` makes each frame a message (its id, data in hex and flags), takes only the `ids` given (an id, or an
  id and a mask) through the kernel's own filters, and decodes named signals as a CAN database describes them:
  start bit, length, byte order, sign, scale and offset. `to: can:` writes each message as a frame, only with the
  `ids` it lists when it lists them. Elsewhere than Linux it says CAN needs Linux (SocketCAN)
  ([can](docs/connectors/can.md)).
- **A `ros2` connector** for ROS 2 topics, through rosbridge (its protocol version 2, JSON over a WebSocket, `ws://`
  or `wss://`). `from: ros2:` subscribes to the topics named, each with its message type, and makes each message one
  message keyed by its topic, as the JSON rosbridge gives; `throttle` asks rosbridge to send each topic no oftener
  than that, and a message longer than `max_message` is dropped and logged. A lost connection is made again and the
  topics subscribed to again. `to: ros2:` advertises one topic with its type and publishes each message, a JSON
  object with the type's fields, on it. Nothing of ROS is needed to build or run OpenDuct
  ([ros2](docs/connectors/ros2.md)).
- **A way to ask a chat completions service for no thinking.** An AI credential's `no_thinking` names how its
  service is told - `reasoning_effort`, `reasoning`, `enable_thinking`, `thinking`, `think`, or `none` - and every
  AI step and agent turn that asks for no thinking (all, unless `thinking: true`) then says so; a service that
  refuses the word is asked again without it. Before, only the `messages` shape was told. In the studio it is the
  credential's *Turn thinking off with*, under *Address and API* ([AI steps](docs/ai-steps.md)).
- **HighLevel**: list the contacts with a tag (every page), list every message of the sub-account between two times
  with its state, look up the sub-account (its time zone and details), list its phone numbers and its workflows;
  conversations searched by who wrote last (a lead waiting for an answer). Search contacts no longer counts as a
  change, so a preview runs it. HighLevel was run against a live test account on 2026-12-07 - a trial sub-account,
  its reads only - after fifteen others on 2026-11-16. Sixteen apps were run against a live test account in
  all. No other app has been run against a live account.
- **Google Business Profile**: the accounts and locations, a location's details (hours, phone, website, categories,
  description), how often it was seen in Search and Maps and the calls, visits and direction requests from it, day by
  day, and the searches that found it, month by month.
- **Twilio**: messages filtered by sender and dates, with why one did not arrive (Twilio's error code); the messaging
  services, US brand registrations, US campaign registrations and toll-free verifications, with their states.
- **The studio over HTTPS**: `--studio-tls-cert` and `--studio-tls-key` (`OPENDUCT_STUDIO_TLS_CERT`,
  `OPENDUCT_STUDIO_TLS_KEY`) make the studio serve HTTPS itself, and only HTTPS: TLS 1.3 only, HTTP/1.1 inside it.
  A TLS 1.2 client is refused at the handshake; a plain HTTP request gets `400` saying so, and nothing is served.
  Cookies are then `Secure`, and the one-time addresses of runs that wait start with `https://`. `openduct start`
  refuses one without the other, a file it cannot read, or a key that is not the certificate's, saying which; a
  renewed certificate is taken by a restart. Without them, nothing changes ([security](docs/security.md)).
- **Five apps for US public registries**: **openFDA** (medical device 510(k) clearances, premarket approvals,
  recalls and registered establishments), **ClinicalTrials.gov** (studies searched by status, phase, sponsor class,
  condition and dates, and one read), **USAspending** (contract awards searched by period, industry code, agency,
  place and amount; an award and its recipient), **FDIC BankFind** (banks by state and assets, their quarterly
  financials and branches) and **FMCSA** (trucking and bus companies by state and fleet size, from the Company
  Census File on the Department of Transportation's open-data site). None needs a key; openFDA, the FDIC and the
  open-data site take an optional free one.
- **Five templates that turn public registries into lists**: new FDA device clearances each morning, clinical
  trials that just started recruiting with a company as sponsor, new federal contract awards for chosen industry
  codes and agencies (with a Slack digest if wanted), trucking carriers in a state by fleet size, and banks in a
  state by asset size - each on a schedule, each record written to Google Sheets once, with a work e-mail address
  from Hunter as an option. Nothing goes to a model and nothing is sent to anyone.
- **A list action may say which refusal means none found** (app kit): for a service that refuses a search that
  matches nothing, `none_found: { status: 404, when: "value.error.message == 'No matches found!'" }` makes such an
  answer an empty list, not a failed step. Any other answer of that status still fails the step. openFDA's four
  searches use it: a search that matches nothing gives no records.
- **`cargo xtask bench`**: the broker (produce and consume, one record at a time and in batches, `--fsync always`
  and `never`), single-record latency, pipelines (1 and 8 copies of a log job), one workflow (`runs_at_once` 10 and 50,
  with and without keys) and one pipeline's work per message, each printed as a table from the run
  ([benchmarks](docs/benchmarks.md)).
- **Formulas: tables by their columns, dates by a layout, and a moment made of its parts.** `AddColumns`,
  `RenameColumns`, `ShowColumns`, `DropColumns`, `Column` and `ColumnNames` shape a table and read a field by a name
  worked out as the formula runs; `Lookup(rows, condition, value)` gives a value of the row it finds;
  `DateValue("09/14/2026", "MM/dd/yyyy")` and `DateTimeValue` read a text as a layout says, and
  `DateTime(year, month, day, hour, minute, second)` makes a moment of its parts, and like `Date` refuses a date
  or a time there is none of (month 13, 30 February, hour 24), naming the part out of range - nothing carries over
  into the next month, and a text read by a layout is refused the same way; `Text` writes a time by a zone's
  clock (`{ timeZone: "America/New_York" }`) and a number with a decimal comma (`"de-DE"`); `Rand` and `RandBetween`
  give a number nobody chose. A name that is not plain letters is read in single quotes wherever it stands
  (`'cost-center'`, `'@id'` inside a list function), where it used to be refused. Every example in
  `docs/formula-guide.md` is run as a test.
  Adding months, quarters or years (`DateAdd`, `EDate`, `add_time`) is now written down and tested: the day of the
  month is kept where the month it lands in has it, and that month's last day taken where it has not (31 January
  and a month is 28 or 29 February; 29 February and a year is 28 February). No answer changed.
- **A key's age.** A credential keeps when it was made and when a person last changed its values - typed them in, or
  signed in at the vendor again; a token OpenDuct renews by itself does not count. The Credentials page shows it
  ("changed 2026-03-02"), and `GET /api/credentials` gives `created`, `changed`, `first_seen` and `expires` (seconds
  since 1970; when a token that nothing renews runs out) beside each credential's name, kind and field names - never
  a value. A credential made before these dates were kept says "age not known, first seen" with the day this
  installation first saw it, never a made-up age: the installation marks each one once, when it starts.
- **The `openduct` step lists the workspace's credentials** (`action: list_credentials`): names, kinds, field names
  and those dates, with a viewer's API token, so a workflow can tell a team which keys are due a change. Rotation
  stays a person's act. The step also takes a `sample` - what a test run gives as its result in place of asking the
  studio, as an HTTP step's does - so a workflow that reads the studio's own API (its workflows, a definition, runs,
  credentials) can be tried on something shaped like a real answer ([the openduct step](docs/studio.md#the-openduct-step)).
- **`openduct workflow test --workflows-dir <dir>`**: a test run's `run_workflow` steps find the workflows they run
  among the files of a folder - by a workflow's name, or its file's name without the ending - and run them as test
  runs too. Without it a workflow that runs another could not be tried from the command line. The templates' own
  test gives each template its folder.
- **A goal with a number.** A workflow can say what it is for (`goal:` with `what`, `measure`, an optional `of`,
  `target` and `unit`), and each run that ends well records whether it got there, in numbers and one sentence: "412
  of 415 invoices paid in full (99.3%) - target at least 95%: met". The measure is a formula over the run's own steps
  and the check a comparison - never a model's opinion. A missed goal does not fail the run (a failed run is run
  again, and would repeat what it sent): it is said in the run's record, shown on the Runs page and the run's page,
  counted in the workflow's metrics by day (`goal` in `GET /api/workflows/<id>/metrics`), given by the `openduct`
  step's `list_runs`, `get_run` and `metrics`, counted in `/metrics` (`openduct_workflow_goals_total`), and, with
  `on_missed`, sent to the workflow that looks after failures. `openduct workflow check` reads it and says what is
  wrong in plain words; a test run measures it on the sample. The measured numbers are kept as a run's counts and
  times are, in an installation that keeps no record values too - so a measure is a count or a share, never a
  record's own value ([a goal with a number](docs/studio/goals.md)). A workflow with no goal runs as before.
- **Kept cases, and two versions compared.** A case is an input a workflow is tried on, with what is expected of
  its run (`expect`: how it ends, the goal, fields of named steps), the answers its steps give in place of their
  stand-ins (`answers`), a step made to fail (`fails`), and comparisons in code on what a step gave (`checks`:
  equals, contains, pattern, a number within, a field). Cases live in a folder beside the workflow's file
  (`<workflow>.cases/<name>.yaml`) or in the workflow (`cases:`). `openduct workflow test --cases` runs them and
  prints which passed and what differed; `openduct workflow compare <old> <new> --cases` runs both versions on the
  same cases and says for each whether the new one is better, the same or worse - by what the case expects, then
  the goal, then its measure - and fails when it is worse. In the studio a workflow's own cases are run on request
  (`POST /api/workflows/<id>/cases/run`) and before it goes live - turned on, changed while on, or pushed on: when
  one fails a person is shown which and may go on all the same; a token cannot. Cases are test runs - nothing is
  sent, no model is asked - so they prove the fixed steps, not a model's judgement
  ([kept cases](docs/studio/cases.md), `examples/cases`).
- **A model-swap check.** `openduct workflow compare-models <workflow> --cases --models a,b` runs the kept cases
  once for each model named, the AI steps asking that model, and prints for each: cases passed, the goal's measure
  over the cases, tokens in and out, and time. What passes is decided by the cases' own comparisons in code; no
  model grades another's answer, and nothing ranks the models. Without `--ask` nothing is sent - each AI step gives
  the answer its case holds, for that model where the case has one (`models:`). With `--ask` and the models'
  credentials (`--credential name=file`, a file only its owner may read), only the AI steps' requests go out,
  masked; the tokens likely to be sent are said before, and those reported after
  ([kept cases](docs/studio/cases.md#the-same-cases-another-model), `examples/cases/sort-a-message.yaml`).
- **What a run cost.** The installation's admin sets a price list - for each model, the price of a million tokens
  in and out, in one currency, each price with the day it was set (Settings, Prices, or
  `PUT /api/installation/prices`). OpenDuct comes with no prices: the list is empty until then, and runs show tokens
  only. With it, a run that asked a model says what that came to - "about 1.7 cents (prices set 2026-12-06)" - on
  its page, in the API (`cost` with each run), in the `openduct` step's `list_runs` and `get_run`, and added up by
  day in a workflow's metrics (`cost`, with tokens by day whether or not there are prices). Where a workflow's goal
  counts something, the cost of one is said too. Money is worked out when a run is read and never kept with it, so a
  price put right puts every figure right. A run's outline now keeps the name of the model beside its token counts,
  in an installation that keeps no record values too. `openduct workflow compare-models --prices <file>` says what
  each model's tokens cost on the same cases ([what a run cost](docs/studio/cost.md)).
- **An agent tried without a model.** An agent step's `sample` - and a kept case's `turns` for the step - holds the
  model's recorded turns: what it said and which tools it called. A test run then runs the agent for real on them:
  the loop, every tool call checked against the tool's schema and the allow list, the tools (as a test run runs
  them, or answered by the case), the turn, call and token limits, the check of a JSON answer. No model is asked.
  When the agent needs a turn the recording does not have, the step fails saying which; a call to a tool the agent
  does not have is refused and said to the model as in a real run. Before, a test run showed an agent's first
  request and nothing more ([AI agents](docs/studio/ai-agents.md#trying-an-agent-without-a-model),
  `examples/cases/shop-assistant.yaml`).
- **Replay of a kept run, and "keep this run as a case".** A run kept whole can be put through a version of its
  workflow again: its own input, with every step that reaches outside answered from what the run recorded - nothing
  sent, no model asked - and each step compared with the kept run (`same`, `differs` with what changed, `from the
  kept run`, `ran now, not then`...), then how the run ended and its goal, then and now. On a run's page (**Replay
  on this version**), over the API (`POST /api/workflows/<id>/replay`), and as `openduct workflow replay <file>
  --run run.json`, which fails when the version does not do the same. A replay stores nothing. A person can keep a
  run as a case (**Keep as a case**, `POST /api/workflows/<id>/cases`, `--keep-as <name>`): its input and its
  outside steps' results, masked as a request to a model is, with how it ended and its goal as what is expected. A
  token cannot. Both are refused where no record values are kept and for a workflow that hides its runs' values
  ([kept cases](docs/studio/cases.md#replaying-a-kept-run)).
- **An agent's whole exchange.** Where the installation keeps run data, an agent step's record also holds every
  message of the conversation as the model was given it - the instructions, the input, each turn's words and tool
  calls with their whole arguments, each tool's result as the model read it, and the answer (`exchange`) - where the
  record's own `turns`, `calls` and `transcript` cut each text at 2,000 characters. It is masked as the requests
  to the model were, and bounded at 512 KiB (past that the largest texts are left out, saying so). The run's page
  shows it under the agent's calls. An installation that keeps no record values keeps nothing more than before
  ([AI agents](docs/studio/ai-agents.md)).
- **A test run of a workflow that is not saved.** `POST /api/test` with a definition is a test run of it - on the
  `input` sent or its own `sample`, sending nothing - and with `"cases": true` its own kept cases are run too.
  Before, the studio's test needed a saved workflow's id; a draft can now be tried before there is anything to
  save ([kept cases](docs/studio/cases.md#in-the-studio)).
- **Folders and tags.** On the **Workflows** page, **New folder** makes a folder, inside another one or at the top;
  a folder is renamed, moved and deleted from its buttons, and the trail above the list leads back up. A workflow or
  a credential takes up to 20 tags; the tags above the Workflows and Credentials lists narrow them, and the search
  box looks at names and tags in every folder. Neither saves a version or changes a run
  ([finding and keeping work in order](docs/studio/organising.md)).
- **Versions named, compared side by side and restored.** In a workflow's **Versions** view, **Name it** gives a
  version a name and a note; **Compare** puts two versions side by side, each step marked added, removed or changed,
  with its settings before and after; **Restore** saves an earlier version again as the newest, the versions in
  between kept ([versions](docs/studio/organising.md#versions-named-side-by-side-restored)).
- **What uses what.** The editor's **Uses** view lists the credentials, apps, workflows, variables, topics, data
  tables and lookup files a workflow uses - one the workspace lacks marked *missing* - and the workflows that use
  it. The Credentials page says which workflows use each credential, or *Not used*
  ([what uses what](docs/studio/organising.md#what-uses-what)).
- **Notes and groups on the canvas.** *Add a note* writes a note beside the diagram, level with the step it is
  about; *Group steps* draws a named frame around steps that belong together. Both are saved with the workflow and
  never read by a run ([the studio](docs/studio.md#building-and-trying)).
- **A `mongodb` step** finds, inserts, updates and deletes the documents of a collection, and puts them through an
  aggregation pipeline, on MongoDB or Atlas ([MongoDB](docs/studio/mongodb.md)).
- **An `ldap` step** searches, adds, changes and deletes the entries of a directory - OpenLDAP, Active Directory,
  FreeIPA, 389 Directory Server or any other that speaks LDAP - over TLS unless its credential says otherwise
  ([LDAP directories](docs/studio/ldap.md)).
- **The studio inside a site of your own.** An admin names the sites that may show it (Settings, Embedding); the
  site's server asks for a frame with an API token, and the person sees the studio already signed in, in that
  workspace only and at the role given. Only the sites named may frame it, and what the person changes is in the
  audit log with the site ([embedding](docs/studio/embedding.md)).
- **The public API described in OpenAPI 3.1.** Every installation serves `GET /api/openapi.json`, with no sign-in:
  workflows, their versions and what each uses, runs, credentials by name and kind, variables, folders and tags,
  and embedding. A test holds it to the studio's routes ([the studio's API](docs/api.md)).
- **A studio set up as it starts.** `openduct start --setup-admin <email> --admin-token-file <file>` makes the
  installation's admin and a first workspace as it starts, so nobody takes a new studio over by visiting it first.
  `--no-password-sign-in` takes no password at all. `--studio-key-file` reads the key credentials are sealed with
  from a file outside the data directory, so a copy of that directory opens no credential; a wrong or missing key
  stops the studio starting, changing nothing. Each has an environment variable, and none is on unless given
  ([setting up a studio without a first visit](docs/studio/unattended-setup.md)).
- **Limits for scripts and schedules.** `--script-memory-mib` sets the memory each Code step's script may take (512
  to 65536 MiB, 1024 unless set), `--scripts-at-once` how many run at the same time (the rest wait their turn), and
  `--fastest-schedule-secs` the shortest time a schedule or a trigger that looks for new items may leave between two
  runs, checked when a workflow is saved, pushed, promoted or made live
  ([scripts and schedules](docs/studio/unattended-setup.md#scripts-and-schedules)).

### Changed

- **App sign-ins take their client from the credential.** A credential of an app where a person signs in at the
  vendor (Gmail, HubSpot, QuickBooks...) asks for the **Client ID** and **Client secret** of your own app at the
  vendor, and shows the redirect address to give that app, with a Copy button; **Connect** then signs in there. The client is sealed with the credential and used by the workflows that name it, and what a vendor wants
  beside it (Google Ads' developer token) is typed in with it. **Settings → App sign-ins** is gone, with its
  `/api/oauth/apps` routes: the installation holds no client of its own with any vendor. A credential connected
  before goes on through the installation's earlier registration until it is changed. Each app's README says how to
  make your app at the vendor.
- **Settings in sections**: a rail at the left lists the sections in three groups - You, Workspace, Installation -
  and the one chosen fills the rest (`/settings#alerts` opens one). Every section is one card, its name on a band of
  colour; buttons are plain, and the one that keeps a section's changes is solid, at its foot. Each alert channel
  sits on one line, and the prices show their table only once a model is priced.

- **The studio's new look.** A cool grey page with white panels, hairline borders and one blue for what acts, in
  light and dark. The side starts as a rail of icons, the workspaces in a column beside it that hides and shows
  again; » opens the side with every page's name, as before. Its sections are headed by a hairline. Template cards
  always show *Use this template*; the canvas is a framed grid of small step cards, the + between them always there.
  Every page fits a phone's width and a tablet's without spilling over.
- **A Set step's fields, as a list of names and values.** Each value is marked **ƒ** when it is a formula and **Aa**
  when it is text, and the mark switches the view between the two: the value means the same either way. A formula
  shows without its `{{ }}`, which the workflow file keeps; in text, each field or formula is a chip. A field's name
  and value have no border until one is clicked, and the × that takes a field away shows its circle only under the
  pointer. A long formula is one line until it is clicked; then it opens across the window, one part to a line, with
  numbered lines and its brackets in two alternating colours. A field of the step's input clicked meanwhile goes
  into the formula, and Escape or a click outside closes it.
- **A workflow's header is a bar of its own**: its name and what starts it, its views (Build, Runs, CatchErr,
  Versions, Uses, which stay in place in all five), then what you do. The on/off switch says *Draft* (nothing starts
  it but Test) or *Live* (its trigger starts runs). *Promote* shows only in a workspace that is an environment with
  one after it you may change; before, it showed everywhere and said "This workspace is not an environment".
- **Draft and live, in every word the studio says.** Its pages, and the refusals of its API, say a workflow is a
  draft or live where they said off or on: running a draft by hand answers 409 "the workflow is a draft: make it live
  to run it", a webhook or an app's delivery to one 503 "the workflow is a draft", and a workspace with a live
  workflow is kept until its workflows are drafts. The API's and the files' own words (`active`, `turn_on`,
  `on: false`) are unchanged.
- **Long lists come in pages**, the pager at the top right of each page's toolbar: workflows, templates, pipelines,
  credentials, files, tables, apps, members and a workflow's versions, as runs, logs and the audit log were. Logs
  read like the audit log: a header over the columns, a line between entries, and the level as a small tag.
- **The open pages' tabs keep a readable width**, the row scrolling past them with ‹ and › at its ends.

- **A guarded agent that waits for a person is not checked again when its run goes on.** Its guard's verdict on its
  input - that it passed, and what was found, never a value - is kept with where the agent stood, and the run goes
  on by it: a topic is judged by a model once, not again after the wait, and a call a person approved is not
  refused by a second judgement of the same input. The agent's answer is checked as before
  ([AI agents](docs/studio/ai-agents.md)).

- **An agent's memory is kept masked.** What an agent's memory keeps - and what the memory step adds - is now masked
  as the model was shown it, where the installation masks its model calls (the default). A memory kept before stays
  as it was until its next turn is kept. A later run's model sees placeholders where earlier turns had personal data
  or secrets, and a tool it gives one of them is refused back to it; `memory: {masked: false}` keeps turns as said, as
  before ([AI agents](docs/studio/ai-agents.md#what-an-agent-keeps-and-where)).

- **A workflow with a `run_workflow` step runs as one whose runs may wait** (not one started by a topic or by
  failures): its run is kept, and goes on, as a run with an approval is; `links.<step>` of a `run_workflow` step is
  the address of whatever waits inside the workflow it runs.
- **Run again goes on from the step each run failed at.** CatchErr's *Run all again* takes the steps that had ended
  before the failed one from the run's history instead of doing them again; *Run all again from the start* (or
  `{"from": "start"}` to `POST /api/workflows/<id>/failed/run`) runs every step again, as before. A run whose
  history kept no values runs from its first step.
- **A step's record says where it ran and carries a fingerprint of its settings** (`place`: the loop item or branch;
  `print`), in a run's history and its outline - neither holds a value of the run's.

- **A model on Ollama is asked not to think on the chat completions shape too.** A credential made from the Ollama
  choice sends `"reasoning_effort": "none"` unless its `no_thinking` says otherwise or the step says `thinking:
  true`. A thinking model there spent `max_tokens` on thinking: answers were slow, structured answers came back
  malformed, and agents ran out of turns. Set `no_thinking: none` on the credential for the earlier behaviour.

- **The built-in `think` tool is offered to a model as a notepad: `notepad`, taking a `note`.** It was offered as
  `think`, taking a `thought`, described as a place for the model's reasoning: a hosted model stopped with a refusal
  on its first turn (`content_filter`) whenever the tool was among an agent's tools. Asked live (2026-12-07), the
  hosted service refused every request whose instructions asked the model to use the tool while it was named
  `think`, or took a `thought`, or was described with a list of what to weigh in it ("which rules apply"); a
  `notepad` taking a `note`, described in a few plain words, was used. The record's call is `notepad` with
  `arguments.note`, where it was `think` with `arguments.thought`. Workflow files still write it `- think`, `allow`
  takes `think` too, and a name given with `{think: true, name: ...}` is kept ([agents](docs/studio/ai-agents.md)).

- **A push no longer asks for what only switched-off steps use.** `openduct workflow push` and `diff` (and a
  promotion, and a deploy from Git) refused a workflow when the workspace lacked a credential, lookup file, data
  table or other workflow it named anywhere - also one named only by steps behind a setting the workflow leaves off,
  such as a Google credential behind `google_account` left empty in its first `set` step. Such steps are now found
  from the workflow's own settings, and what only they name is said as a warning with the steps that use it, not a
  refusal; they fail, saying what is missing, if they are switched on before it is added. Only what is certain counts
  as switched off: a condition that reads nothing but the fixed values of a `set` step before it. Everything else is
  checked as before ([CI/CD](docs/cicd.md)).
- **A step's window in colour.** Its three parts are white panes, each with a band along its top and a label at the
  start of its head: Input in blue, the step's settings (Set) in orange, Output in green. What the input and the
  output show is coloured by type - names in ink, text green, numbers orange, null, true and false blue, counts grey -
  and a box that holds a formula is edged in orange on a light warm ground, each `{{ }}` in it in blue. Nothing inside
  a box or in the data is bold. The dark theme has shades of its own for each.
- **A step's window: its arrows go to the step before and the step after**, in the order the canvas shows them -
  into a branch (its left one first) or a loop and out again - and at the first and the last step they do nothing and
  say so. Moving a step is **Move** beside them: Move earlier or Move later, a place in its own list (the workflow's,
  a branch's or a loop's), naming the step it goes before or after, or saying it is first or last there already.
  Before, the arrows moved the step, which a step alone in its branch or at an end of one could not, and the workflow
  was marked changed all the same.
- **The canvas's ground is white**, with light grey dots, in place of the warm grey it shared with the page. The
  white steps on it, End and the + on a line each have an edge of their own, a shade darker than before, so that they
  stand out on it. The dark theme's ground is a cool near-black. The words on its lines (then, else, for each) sit on
  the same ground.
- **What to look at before a workflow goes live takes no room of its own.** The bar over the canvas is gone: a red
  count shows on Workflows in the side (folded too), on the workflow's tab, on its row in the list and beside its
  On switch; pressed, the list opens in a small window, and Escape closes it. It opens by itself when the workflow is
  turned on or promoted with things still to look at. The workflows list says each one's count.
- **A step's window: Input and Output can be hidden**, each by a small round handle at the foot of the border it
  shares with the settings, and shown again from there; the settings take the room, and the choice is kept in the
  browser. The window moves by its title bar, grows or shrinks from its bottom-right corner, and can be enlarged to
  the whole page, and back, from a button beside close.
- **A reminder before it goes live can be ignored.** Each one in the list has Ignore: it is written into the
  workflow as `looked_at` when it is saved, and not said again by the studio, `workflow check` or a push; the
  list's foot says how many are set aside and shows them again. The enlarged step window keeps its foot in sight,
  and a drag on its title bar brings it back to its size and moves it.
- **One text size across the studio.** The page's text, the side's rows, the tabs, every button and control
  (choices in a row, keys, selects, the window's own buttons, the page heads' buttons) are one size, 13px; hints
  are one smaller, headings in capitals and counts the smallest. Before, the side's rows were a size smaller than
  the page and many controls smaller still.
- **A step's window uses its full height.** Input, Set and Output reach from under the title to just above Done and
  Save, their bottom edges level, each scrolling inside itself; the output fills its pane, its scroll bars at the
  pane's foot.
- **The side's show and hide button is right of the logo** when the side is folded to its rail, as it is when the
  side is open, where it sat under the logo; the rail keeps its width. Folded, the mark is centred on the rail, on
  the line of the icons under it, and the button stands beside it at the rail's right edge. It is called Show the side
  menu and Hide the side menu, its arrows pointing the way the side goes.
- **App sign-ins send people back only to the configured address.** The OAuth callback address is `--studio-url`
  followed by `/oauth/callback` - without it, `http://localhost:<port>/oauth/callback` on this machine alone - and
  never what a request's `Host` names, so a forged host cannot send an authorization code elsewhere. A studio reached
  by another address or through an HTTPS proxy needs `--studio-url` for app sign-ins: **Connect** says so.
  `--studio-url` is now checked at start (`https://` or `http://`, a host, no query).
- **The state of an app sign-in names the installation, is signed with its key and is taken once**:
  `o1.<installation>.<expires>.<sealed>.<signature>`, ten minutes. One changed on the way, replayed, too late, or
  started at another installation is refused in plain words. `--installation-id` (`OPENDUCT_INSTALLATION_ID`) names
  the installation; by default, sixteen hex digits from its key. A sign-in started before the upgrade and finished
  after it is refused: connect again.
- **Topics are created on first use**, as Kafka clients and tools expect. A Kafka client's first write to a topic, or
  its request for one, creates it with the default partition count (`--default-partitions`, the same as a topic
  created without a count): Kafka Connect, the Kafka tools and console producers work without creating topics first.
  A fetch never creates a topic, nor do `openduct send` and `openduct read`. `--auto-create-topics false` (or
  `OPENDUCT_AUTO_CREATE_TOPICS=false`) keeps the old behaviour; with access rules it is off, as before
  ([reference](docs/guide/reference.md#topics)).
- **Formulas: a record keeps the order of its fields** - the order they arrived in for what a message, an answer,
  a table's row or a file holds, and the order written for a record written in a formula. Before, every record a
  formula touched came out with its fields in the order of their names: `{{ JSON({ sku: "MUG", qty: 1 }) }}` was
  `{"qty":1,"sku":"MUG"}` and is now `{"sku":"MUG","qty":1}`; `{{ to_json(value) }}` of an event that arrived as
  `{"id":7,"at":"..."}` was `{"at":"...","id":7}` and is now as it arrived. `JSON`, `ToXML`, `keys`, `values`,
  `ColumnNames`, going through a record by its names, and the records the functions make (`ParseXML`, `Patch`,
  `merge`, `pick`, `Match`) all follow it. It is plain arrival order: a name that reads as a number is not moved in
  front. A name that arrives twice in incoming JSON keeps its first place and its last value. A record means the
  same either way and `=` still holds between two records of the same fields; what changes is text made from one - a
  request's body, a stored payload, a digest of either - and the columns of a file or a sheet made from rows given
  by a formula (`rows: "{{ value.orders }}"`): a spreadsheet or CSV whose columns were in the order of their names
  (`id, note, paid, total`) now has them in the order the fields arrived in (`id, total, paid, note`). Whatever
  reads such a file by a column's place rather than its heading needs a look.
  Expressions (without braces) are as they were: name order.
- **Formulas: `CanonicalJSON(value)` (also `canonical_json`), the text to make a duplicate-check key or a digest
  of**: the value as JSON that is the same whatever order its fields arrived in - the names of every record sorted,
  no spaces, a number without the zeros that say nothing, a time as ISO 8601 in UTC. It is the text
  `to_json(value)` gave before records kept their order, so a key made as `sha256(to_json(value))` before this
  release and as `sha256(canonical_json(value))` after it is the same key: the two templates that make one - *Put
  each kind of Shopify order event on a topic of its own* and *One address for all your shop's webhooks, sorted by
  who sent them* - now use it, and a
  delivery they saw before the upgrade is still recognised after it. **A workflow of your own that keys or digests
  `to_json(...)` or `JSON(...)` of a whole record must be changed the same way**: left as it is, its key follows the
  order the fields arrive in, so an event seen before the upgrade is not recognised as a duplicate once, and the same
  event sent with its fields in another order is taken for a new one. Webhook signatures are not touched: they are
  checked against the bytes the sender signed.
- **Formulas: `h` in a date's layout is always the hour of a 12-hour clock**, with or without AM or PM beside it;
  `H` is the hour of the day. `{{ Text(placed, "hh:mm") }}` at 15:42 was `15:42` and is now `03:42`; write
  `"HH:mm"` for `15:42`. No template or app used `h` without AM or PM. Read by a layout, `h` takes 1 to 12.
- **Formulas: `Time` and `TimeValue` write the thousandths of a second**: `{{ Time(17, 30) }}` is `17:30:00.000`,
  where it was `17:30:00`. `Time` takes them as a fourth value, and `TimeValue` reads `15:42:10.250`.
- **Formulas: in a date's layout, `a` is AM or PM and `E` the day's name.** `{{ Text(placed, "h:mm a") }}` is
  `3:42 PM` and `"EEEE"` is `Monday`; both letters used to be written as they stood. Put a word with either letter
  in it between single quotes: `"d 'at' HH:mm"`.

### Fixed

- **A trigger changed to look elsewhere starts from now.** A polled trigger - an app's, a database's, a folder's, a
  feed's, a mailbox's - given another search, table, folder, feed or account went on from what it had seen where it
  looked before, so everything already there that it had not seen ran as new: changing a Gmail trigger's search to a
  label ran the emails that already had it, and changing a Salesforce trigger from leads to contacts would run up to
  200 old contacts. Its first poll after the change now notes what is there and runs nothing, as on the day it was
  turned on; changing only how often it asks, or how many items it takes, changes nothing.
- **A failed step says what happened, in an installation that keeps nothing.** In place of an error's words a run's
  history said only "not kept"; it now says what happened in fixed words and a status code - *answered 403*, *timed
  out*, *could not be reached* - never what the service said.
- **A preview no longer makes or changes Gmail labels.** Gmail's *Make a label* and *Move or label an email* were not
  marked as changes, so a preview sent them for real; it now only shows them, as it shows a sent email.
- **Connecting an app at its vendor finishes in a browser.** Coming back from the vendor's sign-in page (Google's,
  for Gmail), a browser kept the studio's session cookie back, as it does for a visit another site sends, and the
  studio said "sign in to the studio first". It now answers that first visit with a page that sends the person on
  at once from the studio itself, and the cookie comes along; the session cookie stays strict.
- **A credential never connected says so, and is not tried again.** An app whose sign-in was started but never
  finished said "its sign-in has run out"; it says it is not connected yet. A step with tries left fails at once on
  an error no next try can mend - a credential not there, not connected or run out, a key or access refused (401,
  403) - instead of waiting between tries: a Gmail step with three tries spent 30 seconds on a credential nobody had
  connected. Timeouts, 429, 5xx and other answers are tried again as before.

- **A run going on after a wait takes an AI step's routes as they were.** A `classify` or `sentiment` step with
  category steps, answered before the wait, ran none of its route's steps when the run went on.

- **A failed agent step keeps what it did before it failed**: the turns it was answered, every tool call (a tool that
  ran has had its effect), the transcript and the tokens used are in its record beside the `error`, where only the
  error was kept ([agents](docs/studio/ai-agents.md)).
- **A run that waited for a person says what the whole run used.** Its last record's `usage` holds the model calls,
  tokens and bytes of the parts before the wait too, where it held only what came after - 0 model calls and 0 tokens
  for a run whose agent had worked before the approval. `usage_before` says what the earlier records counted
  already, so the installation's usage adds nothing twice; a step from before the wait keeps its `masked` counts
  ([usage](docs/studio/installation.md#usage)).
- **Tokens in count what a `messages` service read from its cache.** Such a service reports `input_tokens` for what
  it read afresh and the cached part beside it (`cache_read_input_tokens`, `cache_creation_input_tokens`); only the
  first was counted, so a step on a local service that caches the conversation's start showed a fraction of its
  tokens, and `max_total_tokens` did not stop it. All three are counted now - in an AI step's and an agent's `usage`,
  a chat's streamed answer, a computer step's `tokens` and the run's totals - and the limit is on the sum
  ([AI steps](docs/ai-steps.md)).
- **A tool is never given a masked value's placeholder as if it were a value.** A model that wrote `email 1` for
  `[email 1]` as a tool's argument had the tool run with those words, which found nobody; one that made a
  placeholder up had it passed on. A placeholder written another way as a tool's whole argument - `email 1`,
  `<email 1>`, `[email_1]` - is now the value it names, when that request masked one of that kind and number; one
  made up (`[email 7]`) is refused back to the model, which is told which argument and how a masked value is
  written, and may call again. Words inside a longer text, and the answer's own text, are left as written; nothing
  is loosened in what a model is sent ([masking](docs/ai-steps.md#what-is-masked-before-a-model-is-asked)).
- **`workflow check` no longer takes a browse tool's or a command's `secrets` for a key written into the step.**
  `secrets: {password: portal.password}` names a credential's field - the way to keep a secret out of a step - and
  was warned of as `[key-in-step]`, in a `command` step or tool as in a `browse` tool. A key of a known shape
  written there is still found.
- **A command whose reader goes away stops quietly.** `openduct workflow check orders.yaml | head -1` ended with a
  panic ("failed printing to stdout: Broken pipe") and status 101, as any command but `read` did when what it wrote
  to was closed. Every command now stops without a word, with status 141
  ([command reference](docs/guide/reference.md)).
- **A computer step whose model never uses the desktop fails**, saying so with the model's words, where it ended
  as done with no action - a model with no computer tool answers in words alone. A computer step that fails keeps
  its actions, pictures, turns and tokens in its record beside the error
  ([computer use](docs/studio/computer-use.md)).
- **A model whose service refuses two settings is asked again for each.** A service that takes neither
  `temperature` nor the usual way of saying "no thinking" refuses them one answer at a time; a step asked again
  once in all, so every agent and AI step with a `temperature` failed on such a model with "`temperature` is
  deprecated", though the documentation said it would be asked again without it. Each kind of refusal is now put
  right once - three requests at most - and an agent's record says what was left out
  (`metrics.ignored_settings`), as an AI step's does ([agents](docs/studio/ai-agents.md)).
- **An `openduct` step in a workflow file may name its workflow by name.** A push or a promotion gives it the id the
  workflow has where it lands, as it does for `run_workflow`, and refuses the file when the workspace has no
  workflow of that name; before, the file was pushed as it was and the step failed in every run. A name that still
  reaches a run fails saying how a workflow is named ([CI/CD](docs/cicd.md)).
- **An API token's requests a minute are set where it is made, and a refusal past them says how to get more.**
  Settings, API tokens takes *Requests a minute* (120 unless set, at most 1,000), which only `POST /api/tokens`
  took (`per_minute`); a program that polled approvals reached 120 within a minute. A request past the limit is
  answered as before - `429`, `Retry-After` - and now names the limit and how a token with a higher one is made.
  The default is unchanged ([studio](docs/studio.md#cicd-api-tokens-environments-and-git)).
- **A password typed for an account can be shown before it is sent.** The first account's, the one asked at
  sign-in, the present and new ones in Settings and a first one for someone added are hidden as they are typed, as
  before, and the button beside each shows it and hides it again; it is named for what it will do, and is reached
  from the keyboard. The fields stay password fields to a browser's password manager, and a shown password is not
  spell-checked. A credential's secret is never shown back ([studio](docs/studio.md)).
- **`openduct workflow check` counts the steps once.** Its first line counted the top-level steps only, its
  long-workflow warning every step: 22 and 53 for the same file. Both count every step a run may take, those in
  branches and loops too, and one step is "1 step".
- **Sign out is in sight again** at the foot of the side, beside light or dark and settings, and the name beside them
  is whole whenever there is room for it: the row is held to the side's width, the name is at the side's own size,
  as the pages above it are, and the three buttons stand side by side, so that a name such as "Studio Admin" shows
  whole. A name too long for the room left ends in an ellipsis, the whole of it in its tooltip. Before, the row kept
  the width of the whole name and Sign out went past the side's edge, a name as short as "Studio Admin" included.
- **The canvas's lines are seen**: the branch and connection lines are a darker grey, at least 3:1 on the canvas's
  ground in the light theme and the dark one, inside a loop's box too, and their arrowheads are the lines' colour, not
  a lighter grey of their own. A step that did not run is still faded as a whole, with no mark; its second line is in
  ink, so that it still reads faded (in grey it was about 2:1).
- **A step that did not run says why** in its window's Output, from what the run's record holds: the side of a
  branch it is in and the side the test went, with the value that decided it when the condition reads one ("as
  own_twilio is false"); a loop that had no items; the step that failed or stopped the run, with a button that opens
  it; or what the run waits for. A step not tested yet says so. Before, every step that did not run said an earlier
  step ended the run, a branch the test did not take included.
- **A produce or fetch is answered as soon as it is done.** Each one waited for the next tick of a timer (about a
  millisecond) even with no quota to hold it back. Measured on an arm64 laptop: one record at a time on one connection
  with `--fsync never`, about 13,000 records a second instead of 770, and a round trip of 0.15 ms instead of 1.3 ms;
  one workflow, about 5,400 runs a second instead of 600 (6,100 with `--fsync never`).
- **A step's window shows the trigger a preview really ran on.** Its Input showed what a trigger of that kind gives,
  made up; it shows what the trigger gave - a webhook's method, path and headers, a chat's session - as a run sees it.
  A field clicked there goes into the box as `{{ path }}`.
- **An agent's remembered tool calls are shown.** In an agent step's output, an earlier turn in which the model called
  a tool was an empty message; it shows the call, as `order_status({"id":"A-1042"})`.
- **A credential's kind is named the same everywhere.** A step's list of credentials gave each one's kind by its code
  (`ai`, `postgres`); it names it as the Credentials page does (*AI model*, *Postgres*), and a custom app's credential
  by its app's name.
- **A step's name is shown whole** in its window's bar: a long kind ("Loop (for each)") is cut short first.
- **The dashboard's chart puts today's runs under today.** Each bar is the 24 hours up to its right edge, and it was
  named by the day it started on: a run of this afternoon stood under yesterday's date.
- **Where code steps cannot be confined, the editor says why** this machine's Python or Node.js cannot be chosen, and
  that an admin may run them anyway with `--allow-unconfined-code-steps`.
- **The audit log's and the Runs page's search boxes** show their whole hint.
- **`openduct workflow diff` is not written down as a push.** It changes nothing, but the audit log had it as
  `workflow.pushed`, done; a diff is left out of it now, as a preview is.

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
