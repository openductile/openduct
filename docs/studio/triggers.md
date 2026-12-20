# Triggers

| Trigger | Starts a run when |
|---|---|
| **Webhook** | Another system calls the workflow's address. The address is random; a token may be asked for as well (header, bearer token, or `?token=`), or callers [sign in](#signing-in-a-webhooks-callers) with a user name and password or a JWT; calls may be taken [only from some addresses](#calls-only-from-some-addresses), and a caller who keeps failing to sign in is [shut out for a while](#too-many-failed-sign-ins). An AI step's or an agent's words may be [sent as they are written](#answering-as-it-is-written), and a call sent again - by its key - [answered as the first was](#repeats-taken-as-one), without a second run. The delivery is kept on the workflow's topic before it is answered `202`, or, with a *Respond to webhook* step, answered with the status and body - or file - the step gives: see [answering the caller](#answering-the-caller). |
| **Schedule** | Every so often - `30s`, `15m`, `1h`, `1d` - counted from midnight UTC (every 15m runs at :00, :15, :30 and :45); or at [set times](#schedules-at-set-times), in a time zone; either [give or take](#give-or-take) a while. In a cluster each time runs once. |
| **Topic** | A message arrives on a topic. Its runs [wait for an answer](#runs-that-wait-in-a-workflow-started-by-a-topic-or-a-failure) only when it says `may_wait: true`. |
| **By hand** | `trigger: manual`. Someone presses **Run** in the editor, or a program calls `POST /api/workflows/<id>/run` (a live workflow's run is queued). |
| **When one fails** | A run of another workflow fails: its record, its error and the step it failed at. *Those sent here*: the failed runs of every workflow that names this one under *When a run fails, also send it to* - one workflow for the failures of many ([runs](runs.md#one-workflow-for-the-failures-of-many)). *One workflow's*: every record that workflow sets aside. |
| **Form** | Someone fills in a form the studio serves at the workflow's own address, `/forms/<random>`. Each answer, checked, is a run: `value.<field>`. See [forms and runs that wait](forms.md). |
| **An app** | Something new in an app: an email, a row, a file, a message, an order, a payment, a form answered. Some apps are asked every so often (a poll), others send each one as it happens (a webhook). See below. |
| **Chat** | Someone writes in the workflow's chat: on a page of its own, on a site (a script tag or a frame), or from a front end of one's own (JSON). See [the chat](chat.md). |
| **A database** | A row is added to a table, or changed, in MySQL, SQL Server or PostgreSQL: see [database triggers](sql-databases.md#database-triggers). |
| **New files** | A new (or changed) file is in a folder: on an SFTP or FTP server, in S3, Azure, Google Cloud Storage, Dropbox, Box, OneDrive or Google Drive, or in a folder of this machine. See [storage](storage.md#triggers-new-files-and-a-redis-channel). |
| **Redis** | A message is published on a Redis channel. See [storage](storage.md#triggers-new-files-and-a-redis-channel). |
| **A feed** | A new item is in an RSS, Atom or JSON feed: a blog's post, a site's news. See [a feed's new items](web-pages.md#a-feeds-new-items). |
| **New email** | A new message is in a folder of any mailbox, over IMAP. See [a mailbox, over IMAP](email-and-messengers.md#a-mailbox-over-imap). |
| **A device's event** | A device on Device Connect sends an event: an alarm, a reading out of range, a run finished. See [the `device_connect` trigger](../connectors/device_connect.md#the-device_connect-trigger). |

## Several triggers on one workflow

A workflow may be started more than one way: requests that come by email, from a chat app and from a form on a web
page, handled by the same steps. In place of its one `trigger:`, it names each in `triggers:`:

```yaml
triggers:
  - name: mail
    gmail: { when: new_email, credential: gmail, q: "in:inbox", every: 2m }
  - name: chat
    slack: { when: message, credential: slack }
  - name: web_form
    form: { title: Ask for help, fields: [{ name: email, type: email, required: true }, { name: message, type: long_text }] }
    sample: { email: kim@example.com, message: The booking page shows no free times }
steps:
  - name: came
    switch:
      cases:
        - { label: email, when: '{{ trigger.name = "mail" }}', steps: [...] }
        - { label: chat, when: '{{ trigger.name = "chat" }}', steps: [...] }
      default: [...]
```

- **Each run starts from the one trigger that fired**, and nothing waits for the others. It says which in
  `trigger.name`, beside its kind (`trigger.trigger`: `webhook`, `schedule`, `app` ...): a Switch on `trigger.name`
  gives each one's fields one shape before the steps they share. The runs' history shows it (`webhook · shop`), and
  so does CatchErr; **Run again** keeps it; a run's trace has it as `openduct.run.trigger`.
- **A name** is letters, digits, `_` and `-`, starting with a letter, at most 40; each its own. A workflow has at
  most ten triggers. Each may have a `sample` of its own: what a test of it runs on (the workflow's `sample` for one
  with none).
- **Each keeps what is its own.** A webhook has its own address, `/hooks/<hook>/<name>` - its token or the credential
  its callers sign in with, the addresses it takes calls from, its streamed answer, all its own; what follows the
  name is the call's `path` (`/hooks/<hook>/shop/orders/9` is `/orders/9`). An app's webhook (Slack, Stripe ...)
  takes its deliveries at the same kind of address, and is registered with the app on its own. A form is at
  `/forms/<hook>/<name>`. When only one trigger takes calls, `/hooks/<hook>` (or `/forms/<hook>`) reaches it too. A
  schedule keeps its own times, and an app's poll what it has seen, by the trigger's name: in a cluster, each time
  runs once and each new item starts one run, as with one trigger.
- **A topic, or another workflow's failures**, is read apart from the rest, by a reader of its own: its runs' ids are
  `<name>.<partition>-<offset>`. A topic's messages with the same key run in order, within the partition they come
  from, as with one trigger; there is no order between the runs of two triggers.
- **Failed runs sent here** (*Those sent here*) say the trigger's name in `trigger.name`, and the workflow they failed
  in in `trigger.workflow_name`.
- **Runs at once** (`runs_at_once`) counts every run of the workflow on a node, whichever trigger started it.
- **One Run button.** A workflow has one, whatever its triggers: a run it starts is named after the workflow's *By
  hand* trigger, when it has one, and has no `trigger.name` otherwise.
- **Trying it.** In the editor, *Start from* (beside Preview and Run) picks the trigger; `POST
  /api/workflows/<id>/test` and `/preview` take `"trigger": "<name>"`, and `openduct workflow test --trigger <name>`
  tries one - without it, each trigger with a sample of its own is tried on it.
- **In the editor**, the triggers stand side by side above the steps; *Add another trigger* in the trigger's window
  turns one into a list (the first named after its kind), and the last but one taken away turns it back into
  `trigger:`. A step's Input offers `trigger.name` and the fields of each trigger's own sample.

**What is refused**, when the workflow is saved, naming the trigger (`triggers[1] (chat)`) and what to do: `trigger`
and `triggers` both; a trigger without a name, or with one another has; two *By hand* (one Run button); two chats (a
workflow has one chat, at `/chat/<hook>`); two that take the failed runs sent here, or that read the same workflow's
failures, or the same topic; two set alike (but for webhooks and forms, each at its own address), or two polls of
the same thing with the same sign-in - each would start two runs for one thing; and a topic's or another workflow's failures' trigger without `may_wait: true` in a workflow
whose runs wait ([below](#runs-that-wait-in-a-workflow-started-by-a-topic-or-a-failure)).

`triggers:` changes nothing in a file without it, so the file's `format` stays as it is. A release before it refuses
such a workflow (`"triggers" is not a workflow setting`): in a cluster, put one live once every node runs a release
that has it.

## Runs that wait, in a workflow started by a topic or a failure

A workflow started by a topic, or by one workflow's failed runs (*One workflow's*), waits for an answer - a form, an
approval, a wait for a call, an agent's call a person approves first, a workflow it runs whose step waits
([forms](forms.md)) - only when its trigger says so:

```yaml
trigger:
  topic: { name: refunds, may_wait: true }     # or: failed: { workflow: orders, may_wait: true }
steps:
  - name: ok
    approval: { title: 'Refund {{ value.amount }} on {{ value.order }}?', timeout: 2d }
  - name: refund
    http: { method: POST, url: https://shop.example.com/refunds, json: '{{ value }}' }
```

Without it, a step that waits is refused when the workflow is saved, and an agent's call a person approves first is
asked in the studio for up to 15 minutes, its run holding its place meanwhile - as before. Two things kept them apart:

- **Where the answer comes.** A run that waits goes on when an event on its workflow's own topic says the answer is
  in. A workflow started by another topic, or by another workflow's failures, did not read its own topic. With
  `may_wait`, it reads it too - for those events only; anything else written there is passed over, not run. A
  waiting run is kept on the log as any other's is, so it goes on after a restart, on any node.
- **The order of messages.** Messages with the same key, in one partition of the topic, run one after another, in
  order: the next waits while one runs. A run that waits for a person has stopped running, so **the order holds only
  up to a wait**: the messages after it - with its key too - run without waiting for it, and when its answer comes
  it goes on beside whatever runs then. A workflow whose runs must keep the topic's order to the end does not wait;
  one that can take a later message first - each record decided on its own - may.

The other limits of [runs that wait](forms.md) hold: at most 10,000 runs of one workflow wait at once, a run waits at
most 90 days, and a workflow run by another does not wait. Failures *sent here* by other workflows' `on_failure`
arrive on the workflow's own topic, so such a workflow waits as one started by a webhook does, with no setting.

## Signing in a webhook's callers

In place of a token, a webhook's `credential:` names a credential its callers sign in with. Its kind says how:

| Kind | The caller sends |
|---|---|
| `basic` | HTTP basic: `Authorization: Basic` with the credential's user name and password |
| `bearer` | `Authorization: Bearer` with the credential's token |
| `header` | the credential's header (`name`), with its `value` |
| `jwt` | `Authorization: Bearer` with a JWT: signed with the credential's `secret` (HS256, HS384, HS512) or with the key its issuer holds, checked with its `public_key` (PEM: RSA for RS256-RS512 and PS256-PS512, EC for ES256 and ES384, Ed25519 for EdDSA); not expired and already valid (`exp`, `nbf`, a minute's leeway); of the credential's `issuer` and `audience`, when it names them |

A caller who does not sign in is answered `401` (with `WWW-Authenticate` saying how), and nothing runs. A JWT
signed with `none`, or with the public key taken as a shared secret, is refused. The JWT's claims are the run's
`trigger.jwt` - who called, as the issuer says. The sign-in itself (the authorization header, a `header` credential's
header) is not kept in the run's record. A credential that is missing or cannot check anyone answers `503`.

```yaml
trigger:
  webhook:
    credential: partner-jwt     # a jwt credential: public_key from the partner's identity provider, audience: orders
steps:
  - name: who
    set: { partner: "{{ trigger.jwt.sub }}" }
```

## Calls only from some addresses

A webhook's `allow_from:` lists the addresses it takes calls from: single IPv4 and IPv6 addresses and ranges in CIDR
form, at most 100, each checked when the workflow is saved. A call from anywhere else is answered `403` and starts
no run. Empty or left out, any address may call, as before. It goes with a token or a credential, not in place of
one: an address says where a call came from, not who sent it.

```yaml
trigger:
  webhook:
    credential: shop-hook
    allow_from: [203.0.113.7, 198.51.100.0/24, "2001:db8::/32"]
```

**Whose address.** The caller's address is the one the connection came from. A call through a proxy or a load
balancer comes from the proxy's address - so behind one, as a hosted installation is, the installation must name
its proxies with `--trusted-proxy` or `OPENDUCT_TRUSTED_PROXIES` (an address or a range, repeated or
comma-separated). Only from those is
`X-Forwarded-For` read (or, when there is none, `Forwarded`): from the right, past the named proxies, to the first
address that is not one of them. A forwarded header is never believed by default - anyone can send one. A proxy
that sets only `Forwarded` must also drop an `X-Forwarded-For` its callers send.

## Too many failed sign-ins

A webhook with a token or a credential counts failed sign-ins - a wrong token, password, header or JWT - by the
caller's address. After 10 within a minute from one address, that address is shut out of that webhook for a
minute: its calls are answered `429` with `Retry-After`, and not checked. Each cool-off after the first is twice as
long, up to an hour. A sign-in that works clears the address's count. Other addresses are not affected, so someone
guessing cannot shut the real sender out - unless the two share an address. The numbers are the installation's:
`--webhook-sign-in-failures`, `--webhook-sign-in-window-secs` and `--webhook-cool-off-secs` (or
`OPENDUCT_WEBHOOK_SIGN_IN_FAILURES`, `OPENDUCT_WEBHOOK_SIGN_IN_WINDOW_SECS`, `OPENDUCT_WEBHOOK_COOL_OFF_SECS`).

Each node counts on its own: in a cluster, a caller reaching several nodes has that many tries a minute. The count
is kept in memory, for at most 50,000 addresses at once (an address quiet for an hour is forgotten), and is lost
when the node restarts.

What was refused - a call from an address the webhook does not take, a failed sign-in, a call during a cool-off -
is counted for the trigger's window (*Refused on this node*), with the last few and the addresses shut out now. None
of it is in a run's record.

## Answering the caller

A workflow with a *Respond to webhook* step answers its caller itself. The caller is held until the step has run -
30 seconds, or as long as the step's `within` says (at most `5m`) - and gets the step's `status`, `headers` and
either its `body` (JSON, or text) or a `file`. A run that fails answers `500`; one that takes longer, or ends with no
respond step run, answers `202` as before.

A `file` is a file a step made (a `convert` step's sheet, an HTTP step's download) or one the delivery brought: the
caller gets its bytes, with its type as `Content-Type` and its name in `Content-Disposition`. It is saved as a
download unless `disposition: inline` asks the caller's browser to show it (a picture, a PDF); an HTML, SVG or XML
file shown so is kept from running scripts of its own. Files of up to 10 MiB are answered.

```yaml
- name: answer
  respond:
    file: "{{ steps.sheet }}"          # the convert step's orders.csv
    headers: { x-rows: "{{ steps.rows.count }}" }
    within: 2m                         # the caller waits up to 2 minutes for it
```

## Answering as it is written

A webhook's `stream:` sends its caller an AI step's or an agent's words as the model writes them, instead of waiting
for the run to end. It names the step, and how they are sent: as server-sent events (`as: events`, the default) or
as plain text in chunks (`as: text`). The caller is held as long as it would be without streaming - 30 seconds, or
as long as a respond step's or the stream's own `within` says, at most `5m`. In the trigger's window: **Answer as it
is written**.

```yaml
trigger:
  webhook:
    token: a-long-token-of-its-own
    stream: { step: answer, as: events }   # or: stream: answer
steps:
  - name: answer
    ai: { credential: model, prompt: "{{ value.question }}" }
```

**As events** (`text/event-stream`), sent at once: `start` with the run's id; `text` with each piece; `reset` when
the step starts its words again (an agent's next turn, or a retry) - what was shown is to be cleared; and one last
event: `answer` (the step's whole text, and a respond step's `status` and `body` when one answered), `error` (the
run failed), or `accepted` (the caller's time ran out; the run goes on). While nothing is written, a comment line
every 15 seconds keeps the connection open.

**As text** (`text/plain`, chunked): the words alone. Until the first of them, the caller is answered as without
streaming - a respond step's answer, `500` if the run failed, `202` if its time ran out - and a run that ends before
writing anything answers the step's whole text. Once words are sent, each start again is a blank line, and how the
run ended comes as the `x-openduct-outcome` trailer (`done`, `failed` or `accepted`) to a caller that asks for
trailers (`TE: trailers`); a respond step after that is not sent.

**What is never streamed.** An agent with a [guard](../ai-steps.md#guard-a-text), and a step that a guard step comes
after: their answers are checked before anyone sees them, so a workflow that asks to stream one is refused when it
is saved. The stream uses the chat's channel and its limits: at most 256 KiB of text told, and at most 4,096
answers streamed at once on a node - past that, the caller gets the whole answer at the end. In a cluster, only a
run on the node the call reached is streamed; one on another node is answered whole when it is done.

## Repeats taken as one

Senders send a call again: after a timeout, an answer lost on the way, or - shops and payment services - an event
retried with its own id. Each call sent again would start a run of its own: an invoice e-mailed twice, a payment
booked twice. A webhook's `idempotency:` gives each call a key, worked out from the call, and a call whose key came
before - within the time the key is kept - starts no run: its caller gets the first call's answer again. In the
trigger's window: **Treat repeats as one**.

```yaml
trigger:
  webhook:
    token: a-long-token-of-its-own
    idempotency:
      key: '{{ trigger.headers["idempotency-key"] }}'   # or a sender's own id for the event: '{{ value.id }}'
      keep: 24h          # how long a key is kept: 1m to 7d, 24h unless it says
      required: true     # a call with no key is refused (the default); false: it runs as any call
      failed: answer     # a failed run's repeat gets its failure again (the default); run_again: see below
steps:
  - name: book
    http: { method: POST, url: "https://books.example/payments", json: { amount: "{{ value.amount }}" } }
  - name: reply
    respond: { status: 201, body: { booked: "{{ steps.book.body.id }}" } }
```

A caller sends a payment, and sends it again when its first try times out:

```sh
curl -i -X POST https://flows.example.com/hooks/<hook> -H 'x-openduct-token: a-long-token-of-its-own' \
  -H 'idempotency-key: 8e03978e-40d5-43e8' -H 'content-type: application/json' -d '{"amount": 40}'
# HTTP/1.1 201 Created
# {"booked":"pay_1"}

# the same call again: the first call's answer, and no second payment
# HTTP/1.1 201 Created
# x-openduct-repeat-of: 2-17
# {"booked":"pay_1"}
```

| A call whose key came before | Is answered |
|---|---|
| After the first was answered | The first call's answer - the respond step's status, headers and body, or the `202` - with `x-openduct-repeat-of` naming the first call's run. No run starts. |
| While the first still runs | `409`, with `Retry-After`: the seconds until the first caller's answer is due. After that, the `202` the first caller got. |
| With another body, path or query | `422`, when the key is read from a header. A key read from the body - a sender's own id for the event - names the event, and its resend is answered as the first even when something else in it changed. |
| Whose first run failed | `failed: answer` (the default): the `500` again - nothing the run sent goes out twice. Its record waits in CatchErr, to be [run again](runs.md#a-run-cut-short-and-run-again) once the cause is fixed; that does not change what a repeat is given. `failed: run_again`: the one repeat that comes first runs the failed run again from the step it failed at - as Run again does: the steps that had ended taken from its history, the failed step's requests carrying the same `Idempotency-Key` as before - and gets its answer; others at that moment get `409`. Its record stays in CatchErr too: running it again there runs it once more. |

A call with no key - none in the header, or a formula that gives nothing or fails - is refused `400` (`required:
true`, the default), or runs as any call and is not taken as a repeat (`required: false`). A key over 255
characters is refused `400`.

**The key is worked out after the caller is signed in** - its token or credential checked, its address allowed: a
call refused takes no key. Its formula reads the call alone: `value` (the body) and `trigger` (`headers`, by their
names in small letters; `query`; `path`). The run's record shows its key, as `trigger.idempotency_key`.

**One run, however many come at once.** Two calls with one key at the same moment - on one node, or on several nodes
of a [cluster](../cluster.md) - start one run. Each node writes its claim on the key to the workflow's key log (a
topic, `<workflow>.keys`) and reads the log back: the first claim in the log holds the key, and every node reads the
same order. A node lost after taking a key, before keeping its call, holds it at most two minutes; the next call
with that key then runs - or, if the call was kept after all, gets that run's answer.

**What is kept, and for how long.** For each key: a SHA-256 hash of it, a hash of its call (method, path, query and
body), its run's id and the answer its caller got - not the key itself, not the body, never the caller's token or
sign-in. A key is kept for `keep`, and never longer than the workflow keeps its runs (`keep_runs` `for`,
[runs](runs.md)); the log is deleted an hour after its keys are. An answer over 1 MiB is not kept: a repeat is
answered from the run's history while it has the run, `410` after. A workflow keeps at most 100,000 keys at once:
past that, a call with a new key is answered `429` until some run out. An installation that keeps no record values
refuses the setting ([keep nothing](keep-nothing.md)), and turning keeping off deletes the keys with the runs'
values.

A webhook whose answer is [sent as it is written](#answering-as-it-is-written) cannot treat repeats as one: a
streamed answer is not given again, so a workflow that asks for both is refused when it is saved.

**What the trigger's window shows**, for the node it reached since that node started: repeats answered again,
repeats while the first still ran, calls with another body, calls without a key, failed runs run again, and the
keys kept now. Each node of a cluster counts its own.

**Senders' own keys.** The window offers the keys a sender's documentation names:

| In the window | Key | Kept | From the sender's documentation |
|---|---|---|---|
| By its Idempotency-Key header | `{{ trigger.headers["idempotency-key"] }}` | 24h | The `Idempotency-Key` HTTP header ([IETF draft](https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/)): a client's own key for a request it may send again. |
| Stripe events | `{{ value.id }}` | 4d | Stripe sends an event again, with its id, for up to three days, and asks receivers to log the ids of the events they took ([webhooks](https://docs.stripe.com/webhooks)). |
| Shopify | `{{ trigger.headers["x-shopify-webhook-id"] }}` | 24h | Shopify names `X-Shopify-Webhook-Id` as what tells a delivery's duplicates apart ([ignore duplicates](https://shopify.dev/docs/apps/build/webhooks/ignore-duplicates)). |
| Standard Webhooks senders | `{{ trigger.headers["webhook-id"] }}` | 4d | `webhook-id` stays the same however often a failed message is retried ([the specification](https://github.com/standard-webhooks/standard-webhooks/blob/main/spec/standard-webhooks.md)). |

A sender's resend by hand after `keep` - from its dashboard, days later - starts a run.

## Schedules at set times

In the trigger's window, **How often** chooses: every hour (at a minute past it), every day, weekdays, weekly (on
the days chosen), monthly (on the dates chosen, or the last day), or a cron expression. A schedule may list several
times, and has a **time zone** of its own (UTC unless it says). **Next runs** shows the next five times on that
clock as you change it - or what is wrong, in plain words. In a workflow file:

```yaml
trigger:
  schedule: { every: weekday, at: "08:30", timezone: America/New_York }
# every: hour (at: ":15"), day, weekday, week (on: [monday, thursday]), month (on: [1, 15, last]); at: one time or a list
# or: cron: "0 9 * * 1-5" - minute, hour, day of the month, month, day of the week (six fields: the second first)
```

- **Clock changes:** a time the clock skips runs once, as it jumps; a time it repeats runs once, the first time.
- **Limits:** at most once a second; up to 24 times or cron expressions in one schedule. A time missed while every
  node was down is not run afterwards.
- `value.scheduled_at` is the time it was due, in UTC; `trigger.slot` the same in milliseconds.
- `openduct workflow check` says when a schedule runs next, too.

## Give or take

A schedule of any kind - every so often, set times, or cron - may start each run a while after its time instead of
on the dot: posts that do not go out at machine-exact times, and many workflows on one schedule that do not all
call one service in the same second. In the trigger's window: **Give or take**. In a workflow file, `spread`:

```yaml
trigger:
  schedule: { every: 4h, spread: 15m }   # each run between :00 and :15 past 00:00, 04:00, 08:00 ... UTC
# or: { every: day, at: "09:30", timezone: Europe/London, spread: 10m }   - between 09:30 and 09:40
```

- **Only after, never before.** Each run starts at a time planned between its time and the spread after it -
  never earlier: a time written in a schedule is often a "not before" (a launch, an opening hour, data ready by
  then, the start of a day), and a run before midnight would run on the day before. For "09:20 to 09:40", write
  `at: "09:20"` with `spread: 20m`.
- **Planned, not drawn.** Each time's planned moment is worked out from the workflow's id and the time alone: the
  same every time it is worked out. So **in a cluster** every node plans the same moment and queues the time then,
  and it runs once, as any scheduled time does; a node started again keeps the plan; and **Next runs** and
  `openduct workflow check` show the real planned times, each beside the time it is due. Two workflows on one
  schedule have plans of their own. `workflow check` plans with the file's `id` (or the one made from its name):
  the studio's window, with the workflow's own id.
- **In order.** A run is always planned before the next time is due: runs keep their order, never come together,
  and never start before the run of the time before - across a clock change too, which can bring two times closer
  than the schedule's clock says.
- **Limits:** whole seconds; at most half the shortest time between two of its runs (`2h` for `every: 4h`, `15m`
  for runs at 09:00 and 09:30), and at most `12h`. More is refused when the workflow is saved, saying the most.
- **Missed times:** as without a spread, by the planned time: a time whose planned moment passed while every node
  was down is not run afterwards; one due before a node came back but planned after it still runs.
- **What a run is given:** `value.scheduled_at` is still the time it was due, and `value.planned_at` the time it was
  planned to start, both in UTC; `trigger.at` and `trigger.planned_at` the same, and `trigger.slot` and
  `trigger.planned` in milliseconds. A run's record shows both, also when the workflow keeps no values. An alert for
  a scheduled run that did not start waits for the spread as well.

## App triggers

Choose **An app** in the trigger window, then the app, what starts it (*A new email*, *A new row*, *An event*), the
credential, and the trigger's own settings - a search, a sheet, a channel, which events.

- **A trigger that asks the app** (Gmail, Google Sheets, Drive and Calendar, Telegram, Slack, Notion, Airtable,
  Zendesk, Microsoft 365 mail, HubSpot, Mailchimp, Twilio) asks every few minutes - *Every*, 1m to 1d - and runs each
  new item once, the oldest first, up to *At most* each time (the rest the next time). The first time, it only notes
  what is already there: only what comes after the workflow is made live runs. What it has seen is kept with the
  workflow's runs, so a restart or a node's loss neither repeats an item nor passes one by; in a cluster one node
  asks at a time. When the app refuses (a credential no longer valid, the app down), the run history says why, once,
  and nothing is lost: the next time asks from the same place.
- **A trigger the app calls** (Stripe, Shopify, Typeform, Calendly, WooCommerce, Square, Telegram, Slack's Events API,
  WhatsApp) has an address, shown in the window. For Stripe, Shopify, Typeform, Calendly, WooCommerce, Square and
  Telegram, making the workflow live gives the app the address (and takes it away when it is made a draft): nothing to copy.
  Slack and WhatsApp are set up in their own pages, as the window says; their credential holds the app's signing
  secret (and WhatsApp's, a verify token of your choice). Each delivery is checked against the app's signature: one
  unsigned, forged, or signed more than five minutes ago is refused and runs nothing, and one the node has taken
  before is answered without running again.
- The studio must be reachable from the app at the address it gives (the name you reach the studio by, over HTTPS
  when it runs behind a proxy with `--studio-secure-cookies`): an app cannot send to `localhost`.

A run's `value` is the item (an email with `from`, `to`, `subject`, `snippet` and the whole `message`; a row by its
column names and `row_number`; the app's event), and `trigger.id`, `trigger.app` and `trigger.when` say which one and
from where. The apps' own pages ([apps](../apps.md)) say what each trigger gives.

## Messages that come in bursts

People write in bursts: "hi", then "the sink", then "is leaking", three messages in five seconds. Run each one by
itself and the workflow answers three times, asks the same question twice, and two runs for the same person overwrite
each other's notes. Three settings, written beside a webhook's or an app's own, line a trigger's events up by who
sent them:

```yaml
trigger:
  whatsapp:
    when: new_message
    credential: shop
    gather: { wait: 4s, most: 30s, max_events: 20 }
    one_at_a_time: true
```

- **Who sent it** (`key`). One sender's runs go one after another, in the order their messages came, while other
  senders' go at the same time. The messaging apps know their sender: WhatsApp's `from`, Telegram's chat, Slack's
  channel and user, Twilio's `From`, so their runs are already in order per sender. For a webhook, or to line them
  up by something else, give a formula over the event: `key: '{{ value.customer_id }}'`. A run sees it as
  `trigger.key`.
- **Gather a sender's quick messages into one run** (`gather`, *Gather quick messages* in the trigger window). The
  sender's first message opens a window. Each next message within `wait` (4s unless said, 1s to 1m) holds it open
  longer, never past `most` from the first (30s, up to 10m) nor past `max_events` messages (20, 2 to 100). When it
  closes, one run starts. It is given the last message, with every message in `value.gathered`, in order, photos and
  files too, and their words, one message to a line, in `value.gathered_text`. `trigger.gathered` names the records
  it took. A messaging app knows a message's words; for another event they are its `text`, `body`, `message` or
  `content`, or what `gather.text` says (`text: '{{ value.note }}'`). `gather: true` takes the defaults.
- **One run at a time per sender, waits too** (`one_at_a_time`, *One at a time for each sender*). A run that waits
  for a person (an approval, a form, a chat answer) or a time still holds its sender. What the sender sends meanwhile
  is set aside, then runs after it in the order it came, gathered again when the trigger gathers. It is kept with the
  runs that wait, so a restart or a node's loss loses none of it. It needs an installation that keeps runs that wait.

The provider is still answered at once: a webhook's `202` and an app's own answer do not wait for the window.
Gathering happens on the broker, beside each sender's place in the workflow's topic: the messages wait there, and the
window's times are the messages' own. A restart in the middle of a window, or another node taking the workflow over,
reads them again and gathers them the same way, and a gathered run's history names the messages it took, so none of
them runs twice.

A workflow that asks a person for several things over a few messages - which flat, what is wrong, how urgent - is
what the [intake step](intake.md) is for: each gathered burst is one message to it.

**When not to gather:** where each event is a thing of its own (an order, a payment, a booking), each must run by
itself; a webhook whose run answers its caller (a respond step) is refused, as each call waits for its own answer.
`one_at_a_time` trades speed for order: one sender whose run waits a day holds that sender's messages a day.
