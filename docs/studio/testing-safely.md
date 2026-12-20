# Testing without reaching real customers

A workflow that texts a customer "Your appointment is confirmed" is tested by running it - and a test that goes
green can still have texted someone real: a number left in a record, a sub-workflow that sent its own message, a
calendar that e-mailed the invitation. Remembering to swap credentials before a test is not a guard. In OpenDuct the
guard is in the engine: a workspace marked **development** or **test** reaches only the people on its **test
list**, by every path a run sends from.

## The kinds of workspace

In Settings, Environment, a workspace is marked development, test or production ([CI/CD](../cicd.md)).

| The workspace | Its sends |
|---|---|
| **Development** or **test** | Only to the test list; anything else is held. Test sends are marked `[TEST]`. A production account's credential is refused. |
| **Production**, or not marked | Sent, as always. Its test customers are known, and the daily check watches for them. |

The guard has no off switch. The only way to stop it is to mark the workspace production, and only an admin can
do that; the audit log records it.

## The test list, and what "held" means

In Settings, **Testing safely**, an admin lists who the workspace may reach:

- **phone numbers**, with their country code (`+1 555 0111`, or `0044 20 7946 0123`). A number is compared by its
  digits, so `+1 (555) 010-0111` and `15550100111` are the same. A number written without its country code is
  never on the list: the guard cannot tell whose it is.
- **e-mail addresses**, or whole **domains** (`team.example`: any address there; not its subdomains). Case does
  not matter.
- **chats**: chat ids, channels, rooms, user keys, audience ids (`-1001234567`, `C024BE91L`, `#bookings`), as the
  service names them.

Before an app's action sends anything, the guard reads whom it names. An app marks each input that names a
recipient ([apps](../apps.md#recipient-inputs)): Twilio's `to`, WhatsApp's `to`, Gmail's `to`, `cc` and `bcc`,
Telegram's `chat_id`, Slack's `channel`, Google Calendar's `attendees`. Lists, comma-separated texts and records
are all read.

- **Everyone on the list**: it is sent.
- **Anyone not on it**: the whole send is **held**. Nothing goes out, not even to those on the list - a message is
  never half sent. The step does not fail. Its result says what would have gone, with the credential's secrets
  as •••:

  ```json
  { "held": true, "would_send": { "method": "POST", "url": "https://graph.facebook.com/v21.0/1055/messages",
      "headers": { "authorization": "•••" }, "body": { "type": "application/json", "content": { "to": "555-0100" } } },
    "recipients_blocked": ["555-0100"], "why": "not on the test list" }
  ```

  The run's history shows the step as *held: not on the test list*. The run carries on. **Testing safely**
  counts the sends held in the last day, by workflow and step (`GET /api/testing/held?hours=24`). It does not show
  whom: each run shows that, to those who may see it. With [Keep nothing](keep-nothing.md), a run's outline still
  says a step was held.

The guard works where a run's requests leave OpenDuct, so it covers every path:

- a workflow's own steps;
- a workflow its `run_workflow` step runs;
- an agent's tools;
- an approval's or a form's message sent with `via`;
- the `email` step, checked by its `to`, `cc` and `bcc`.

An app's action that names no one is a different case: the guard cannot tell whom it reaches, so it is held.

- An action of a service that reaches people (an app in the messaging, e-mail, chat, communication or
  notifications category) that marks no recipient, such as a broadcast to all of a channel's followers.
- An action whose recipients are left empty, so that the service sends to whom it knows: a chat webhook's own
  channel, a reservation's guest, an invoice's customer.

The admin can let such actions through by the app's host or id (below): `allow_raw: [slack]` lets a Slack webhook
post to its channel. The actions that do name someone are still checked. An action that only reads is never
checked.

## `[TEST]` marks

A send that goes is marked: `[TEST]` at the start of its text, its message, its subject, its caption, and a calendar
event's title. A message that is already marked is not marked twice. **Mark test sends** in Testing safely turns
this off.

## Calendar attendees

A calendar event is a leak of its own: adding an attendee can make the calendar service e-mail them an invitation.
In a test workspace:

- attendees **not on the list are taken off the event**, and the event is still added, so the booking is still
  tested. The step says how many (`attendees_removed: 1`);
- the service is told to send **no invitation**, whatever the step asked. Google Calendar's actions take
  `tell_guests` (marked `notifies`); in a test workspace it is always off, so Google gets `sendUpdates=none`.

The event is still written into the calendar its credential reaches. Give a test workspace a test calendar's
credential, under the same name.

## HTTP steps to a messaging service

An HTTP step to a messaging service's address (`https://api.twilio.com/...`) does not say who the recipient is, so
the guard cannot check it. The app catalogue knows these hosts from the apps' own hosts and addresses. In a
development or test workspace, such a request is held unless it only reads (a `GET`). `openduct workflow check`
says so before the workflow runs:

```text
  - [send-guard] send: an HTTP step to api.twilio.com is not covered by the send guard; use the Twilio app's action. In a development or test workspace it is held unless the host is allowed.
```

Use the app's action instead: its recipients are checked. If a workflow must use the raw request, an admin can add
the host to **Let these hosts through** (`allow_raw: [api.twilio.com]`). An app's id works too (`slack`), for an
app reached at an address its credential gives. This only lets through what the guard cannot check: an action that
names its recipients is still checked.

## Production accounts

A credential can reach the real business: a live payments key, the real calendar, the real texting number. Give a
test workspace test accounts under the same names. The guard catches a mistake:

- On the **Credentials** page, an admin marks a credential **Production account**
  (`POST /api/credentials/<name>/production` with `{"production": true}`).
- Some are recognised by what they hold, and shown with a badge:
  - a Stripe key that starts `sk_live_`, `rk_live_` or `pk_live_` is live; `sk_test_`, `rk_test_` and `pk_test_`
    are test keys;
  - a Mollie key that starts `live_` is live; `test_` is a test key;
  - an app with a sandbox sign-in of its own (PayPal's `paypal_sandbox`, Square's `square_sandbox`): a credential
    of that sign-in is a test account, and one of its other sign-in is live.

  Nothing else is told apart by its shape (a Twilio account's test credentials look like its live ones), so mark
  those by hand.
- A development or test workspace **refuses to run a step** with a production account: the step fails before
  anything is sent, saying *this is a test workspace and billing is a production account*.
- `openduct workflow push` into such a workspace, and `promote` from one, warn about each production account it
  holds. The dashboard shows it as an alert.

## Test customers

Test with a fixed, made-up customer, not a real one: "ZZ Test", a number the team owns, an address on the team's
own domain, the id the CRM gave them. In Testing safely, **Test customers** lists them, in any kind of workspace.

- **A run whose trigger event names one** (any field, a few levels down: a phone number, an address, an id or the
  name) gets `value.test_identity: true`. Other workflows can check it and leave the record alone, for example a CRM
  rule that texts each new contact:

  ```yaml
  - name: real_customers
    if:
      when: "{{ Not(Coalesce(value.test_identity, false)) }}"
      then:
        - name: welcome
          http: { method: POST, url: "https://crm.example.com/welcome", json: { id: "{{ value.id }}" } }
  ```

  The run's history says so too, even with Keep nothing.
- **A send to one is allowed**, in a test workspace too: they are the team's own.
- **The daily check** (`GET /api/testing/seen?days=1`) lists the workflows whose runs met a test customer, and the
  sends to one. A send to a test customer by a workflow that is not tagged `test` (in its folders and tags) is
  *drift*, and an alert on the dashboard.

## Try the guard

A guard that is never tested can't be trusted. In Testing safely, **Try the guard** runs a chosen workflow for
real, in this development or test workspace, on a record you give. Every phone number in the record becomes
`+1 555 0100` (a number kept for fiction) and every address becomes one that is no one's. The check passes when
the run reached at least one send and every send was held. It says which sends went if any did, and says so if the
run reached no send at all.

```json
POST /api/testing/try
{ "workflow": "<id>", "input": { "phone": "+1 555 0123", "booking": "B-77" }, "label": "new customer", "keep": true }
```

`keep` keeps the check. **Run the kept checks** (`{"kept": true}`) runs each kept check again. A check runs only in
a workspace whose sends are held: in production it is refused. A send that a workflow's `run_workflow` step makes is
held as any other is, but the check counts only the workflow's own steps.

### New and returning customers: two checks

A booking workflow often takes two paths. A new customer is added to the CRM and welcomed; a returning one is found
and only confirmed. Each path has its own sends. Keep one check for each, with a record that takes the run down
that path:

```json
{ "workflow": "<id>", "label": "new customer", "input": { "phone": "+1 555 0123", "email": "new@example.com", "known": false }, "keep": true }
{ "workflow": "<id>", "label": "returning customer", "input": { "phone": "+1 555 0123", "customer_id": "C-1001", "known": true }, "keep": true }
```

## The API

| Request | What it does |
|---|---|
| `GET /api/testing/settings` | The workspace's test list, mark, hosts let through, test customers and kept checks, with its environment and whether it holds sends |
| `PUT /api/testing/settings` | An admin sets `allow: {phones, emails, domains, chats}`, `mark`, `allow_raw`, `identities: [{name, phones, emails, ids}]`; `checks` (a list) keeps only those named. Checked before it is kept: a number without its country code is refused. Takes effect at once |
| `GET /api/testing/held?hours=24` | The sends held, by workflow and step |
| `GET /api/testing/seen?days=1` | The daily check |
| `POST /api/testing/try` | Try the guard |
| `POST /api/credentials/<name>/production` | `{"production": true}` marks a production account; `false` takes the mark off |
