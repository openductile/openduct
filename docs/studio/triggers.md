# Triggers

| Trigger | Starts a run when |
|---|---|
| **Webhook** | Another system calls the workflow's address. The address is random; a token may be asked for as well (header, bearer token, or `?token=`), or callers [sign in](#signing-in-a-webhooks-callers) with a user name and password or a JWT; calls may be taken [only from some addresses](#calls-only-from-some-addresses), and a caller who keeps failing to sign in is [shut out for a while](#too-many-failed-sign-ins). An AI step's or an agent's words may be [sent as they are written](#answering-as-it-is-written). The delivery is kept on the workflow's topic before it is answered `202`, or, with a *Respond to webhook* step, answered with the status and body - or file - the step gives: see [answering the caller](#answering-the-caller). |
| **Schedule** | Every so often - `30s`, `15m`, `1h`, `1d` - counted from midnight UTC (every 15m runs at :00, :15, :30 and :45); or at [set times](#schedules-at-set-times), in a time zone. In a cluster each time runs once. |
| **Topic** | A message arrives on a topic. Its runs [wait for an answer](#runs-that-wait-in-a-workflow-started-by-a-topic-or-a-failure) only when it says `may_wait: true`. |
| **By hand** | Someone presses **Run** in the editor, or a program calls `POST /api/workflows/<id>/run` (a live workflow's run is queued). |
| **When one fails** | A run of another workflow fails: its record, its error and the step it failed at. *Those sent here*: the failed runs of every workflow that names this one under *When a run fails, also send it to* - one workflow for the failures of many ([runs](runs.md#one-workflow-for-the-failures-of-many)). *One workflow's*: every record that workflow sets aside. |
| **Form** | Someone fills in a form the studio serves at the workflow's own address, `/forms/<random>`. Each answer, checked, is a run: `value.<field>`. See [forms and runs that wait](forms.md). |
| **An app** | Something new in an app: an email, a row, a file, a message, an order, a payment, a form answered. Some apps are asked every so often (a poll), others send each one as it happens (a webhook). See below. |
| **Chat** | Someone writes in the workflow's chat: on a page of its own, on a site (a script tag or a frame), or from a front end of one's own (JSON). See [the chat](chat.md). |
| **A database** | A row is added to a table, or changed, in MySQL, SQL Server or PostgreSQL: see [database triggers](sql-databases.md#database-triggers). |
| **New files** | A new (or changed) file is in a folder: on an SFTP or FTP server, in S3, Azure, Google Cloud Storage, Dropbox, Box, OneDrive or Google Drive, or in a folder of this machine. See [storage](storage.md#triggers-new-files-and-a-redis-channel). |
| **Redis** | A message is published on a Redis channel. See [storage](storage.md#triggers-new-files-and-a-redis-channel). |
| **A feed** | A new item is in an RSS, Atom or JSON feed: a blog's post, a site's news. See [a feed's new items](web-pages.md#a-feeds-new-items). |
| **New email** | A new message is in a folder of any mailbox, over IMAP. See [a mailbox, over IMAP](email-and-messengers.md#a-mailbox-over-imap). |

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
