# Email and messengers

## A mailbox, over IMAP

Any mailbox - Gmail, Outlook, a host's own - is read, searched and tidied by the **Mailbox** step, and its new mail
starts runs with the **New email** trigger. Sending mail is the **Send an e-mail** step's (SMTP, or a provider: below), or Gmail's
and Microsoft 365's apps.

| Action | What it does |
| `list` | The `folder`'s messages (INBOX by default), the newest first, at most `limit` (50; up to 500): those that are `unseen`, `flagged`, `from`, `to`, with a `subject` or `text`, `since` and `before` a date (`2026-11-01`), when given. Each is `uid`, `subject`, `from` (`name`, `address`), `to`, `cc`, `reply_to`, `date`, `message_id`, `flags`, `seen`, `flagged` and `size`; `total` says how many met the criteria |
| `read` | One message (`uid`) in full: the same fields, its `text` and `html` (each up to 1 MB; `cut` when longer), its `headers` (names in small letters), and its `attachments` as the run's files - `files: false` gives their names and sizes only, `raw: true` the whole message as a file too (`.eml`). Reading never marks a message seen |
| `mark` | `seen` and `flagged`: `true` sets them, `false` takes them away |
| `move` | To `to_folder` (with MOVE, or a copy and that message alone removed) |
| `delete` | Marked deleted and removed - that message alone, where the server can (UIDPLUS); `expunged: false` otherwise |
| `folders` | The folders, by name, with what the server says of each (`\Sent`, `\Trash`) |

```yaml
- name: email
  mailbox: { action: read, credential: shop-mail, uid: '{{ value.uid }}' }
- name: rows
  extract_file: { file: '{{ steps.email.attachments[0] }}', format: csv }
- name: filed
  mailbox: { action: move, credential: shop-mail, uid: '{{ value.uid }}', to_folder: Archive }
```

- **The credential** (`imap`): `host`, `port` (993; 143 for `starttls` or `none`), `security` - `tls` by default (TLS
  from the start), `starttls` (refused when the server does not offer it), `none` only when you say so - `username`,
  and a `password` or an OAuth `access_token` (XOAUTH2, as Google and Microsoft take it). With a `refresh_token`, the
  provider's `token_url` and the `client_id` (and `client_secret`), the access token is renewed before it runs out
  and once more when the server refuses it, and kept. A `ca` for a server whose certificate the system does not trust.
- **This machine's own network:** a server on a private address is reached only with `--allow-private-network`.
- **Bounded:** a line of the server's answer at most 4 MB, a message read at most 32 MB, an answer to one command at
  most 64 MB; a message's parts at most 10 deep and 200 in all; attachments become files within a run's limits (10
  MiB a file, 20 files) - one past them is listed with why, not kept. A step's work with the server at most two
  minutes.
- **Test and Preview:** a test run reaches nothing and answers with a sample message - a read with a small CSV
  invoice attached - so the steps after it run as they will. A preview lists and reads for real and shows a mark, a
  move or a delete without doing it.

```yaml
trigger:
  mailbox: { credential: shop-mail, folder: INBOX, from: billing@example.com, every: 5m }
  # or: unseen: true; to; subject; idle: true; start: existing; max_items: 50; read: false
```

A run for each new message in the folder: its `uid`, `uidvalidity`, `subject`, `from`, `to`, `date`, `flags`, `text`
and `html` (up to 100 KB each) and its attachments' names and sizes - read the files with a `read` step (`read:
false` gives the headers alone; a message over 4 MB is given its headers alone). The folder is asked every `every`
(5m by default, from 1m to 1d) for the messages after the last one dealt with; its looks are a schedule's times, so in
a cluster one node asks each time, and what it saw - the folder's UIDVALIDITY and the highest UID - is kept with the
runs it starts: a restart or a node's loss neither runs a message twice nor passes one by. The first look notes
where the folder is and runs nothing (unless `start: existing`); a folder rebuilt (its UIDVALIDITY changed) starts
again from then. With `idle: true`, one node also waits for news with IMAP's IDLE where the server offers it, and a
message arriving asks for a look at once - the look still decides what runs. A look that fails is said once in the
history, and the next tries again.

## Sending e-mail: once, and never to an address that bounced

The **Send an e-mail** step (`email`) sends through your own mail server (an `smtp` credential), or `via` a provider
you have an account with - always on your own credential, from an address the provider lets you send from:

```yaml
format: 2
name: Verify a sign-up
trigger: { webhook: {} }
steps:
  - name: verify
    retry: { attempts: 3, wait: 5s }
    email:
      credential: postmark-transactional     # a Postmark credential: its server's API token
      via: postmark                          # or resend, ses, sendgrid, mailgun, brevo, mailjet; smtp is the default
      from: Shop <hello@mail.example.com>
      to: "{{ value.email }}"
      subject: Your code
      text: "Your code is {{ value.code }}."
      stream: outbound                       # Postmark's message stream (SES: a configuration set)
      tags: { kind: verify }
      once: "verify:{{ value.user_id }}"     # sent once for this key
      once_for: 7d                           # remembered for 7 days (30d by default, at most 400d)
```

- **`via`.** The step becomes the provider's own app's send (`send_email`, or `send_with_template` for a Postmark
  template; Resend's `create_email`; [Amazon SES](../../apps/amazon_ses/README.md)'s `send_email`), with the same
  inputs: `to`, `cc`, `bcc`, `reply_to`, `subject`, `text`, `html`, `attachments`, and `from`. A subject is one
  line: a line break in it is sent as a space. `template` and `values` send one of the provider's templates;
  `stream` picks its stream (Postmark, SES); `tags` are kept with the message and come back with its events. What a
  provider cannot do is refused when the workflow is read, not when it runs:

  | Provider | Its limits |
  | --- | --- |
  | Postmark | Up to 50 recipients; a template by its alias or its number; streams (`outbound`, `broadcast`). |
  | Resend | Keeps the key it is sent for 24 hours, so a send whose outcome is unclear is tried again and goes once; no streams. |
  | Amazon SES | Up to 50 recipients; a template by its name; a configuration set as its stream. |
  | SendGrid | Gives no message id back (it answers "queued"); no streams. |
  | Mailgun | One tag; no files; a template by its name. |
  | Brevo, Mailjet | A template by its number; Mailjet takes no tags. |

  A server that blocks the mail ports (25, 465, 587) - as many clouds do - does not stop a provider's API, which is
  reached over HTTPS: send through one there.
- **`once`.** A key worked out for each run (`verify:{{ value.user_id }}`): the first run that sends under it sends,
  and any run after it - a retry, a webhook delivered twice, a Run again - answers with what was sent (`already_sent:
  true`, its `message_id`, when, by which run) and sends nothing. The workspace's ledger keeps each key's digest, the
  message id and the digests of the addresses - never a key or an address as written - for `once_for`. Two runs on
  two nodes that take the same key at once: one sends, the other waits for it and answers what it sent.
- **An unclear outcome.** A send whose request was taken and never answered may have arrived. Through Resend, which
  keeps the key, it is tried again with the same key and still goes once. Through a mail server or another provider
  it is **not** tried again: the step fails with what to check ("check Postmark's log for ann@example.com at ..."),
  the run goes to CatchErr, and a run with the same `once` key is held back the same way. Running it again from
  CatchErr - where a person confirms it may send twice - sends it anyway. Sent by a mail server under `once`, the
  message's `Message-ID` is the key's own, so a mailbox that has it already can put the two together.
- **The suppression list.** An address on the workspace's list - it bounced, its owner complained or unsubscribed,
  or someone put it there - is left out of every send: the step sends to the others and says who was left out
  (`suppressed: [{to, reason}]`); an e-mail whose every address is listed sends nothing (`sent: false`).
  `on_suppressed: fail` fails the step instead. An app's own send action marked as sending e-mail ([apps](../apps.md):
  `sends: email`) leaves listed addresses out the same way, and takes `once` as well.

### Keeping the list from delivery events

Each provider's delivery events come as a trigger of its app, all in one shape - `{event, to, message_id, provider,
reason, at}` and the provider's own as `record`, `event` one of `sent`, `delivered`, `delayed`, `bounced`,
`soft_bounced`, `complained`, `unsubscribed`, `opened`, `clicked` or `other`: Postmark's `delivery_event`, Resend's
`email_event` (signed, checked with the webhook's secret), SendGrid's `email_event` (signed with ECDSA, checked with
its verification key) and Amazon SES's `email_event` (through EventBridge). A **suppression** step keeps the list
from them:

```yaml
format: 2
name: Bounces and complaints kept off the list
trigger: { postmark: { when: delivery_event, credential: postmark-transactional } }
steps:
  - name: listed
    suppression: { event: "{{ value }}", soft_bounces: 3 }
```

A hard bounce, a complaint and an unsubscribe put the address on the list at once; soft bounces (a full mailbox,
a server down for a while) are counted, and the address goes on the list after `soft_bounces` in a row (3 by
default) - a delivery in between starts the count again. `{ add: <address>, reason: complaint }`, `{ remove:
<address> }` and `{ check: <address> }` change or read the list by hand. **Settings → E-mail** shows the list, takes
an address off (once its reason is gone) and adds one. Where the installation keeps no values, the list holds each
address as a digest only: it is still left out of every send, and the page shows its digest. The template *Bounces
and complaints kept off the list, with a weekly digest* does this for Postmark, marks the contact in HubSpot, and
sends each Monday every stream's bounce and complaint rates with a warning above the limits you set.

### Streams and your sending domain

Keep transactional mail (codes, receipts, password resets) apart from marketing mail: a stream of its own in
Postmark, a configuration set of its own in SES, a sending subdomain of its own (`mail.example.com` beside
`news.example.com`) everywhere else - so a newsletter's complaints never slow down a password reset. **Settings →
E-mail → Sending domain** looks a domain up and says in plain words whether its SPF record says which servers may send
for it, whether a DKIM key is published (under the usual selectors, or the one you give), and what its DMARC policy
does with mail that fails both - and what to add when one is missing. It reads DNS and changes nothing.

### The studio's requests for e-mail

These take a signed-in session (changes with its `x-openduct-csrf` token), not an API token:

| Request | Role | What it does |
|---|---|---|
| `GET /api/suppressions` | viewer | The list, newest first: `listed` (each `digest`, `address` where values are kept, `reason`, `source`, `at`), `total`, `soft_bounces_counted` |
| `POST /api/suppressions` `{address, reason}` | editor | Put an address on the list: `reason` is `hard_bounce`, `complaint`, `unsubscribe` or `manual` (the default) |
| `DELETE /api/suppressions/{digest}` | editor | Take an address off the list |
| `GET /api/sends?run=<run>` | viewer | What the ledger holds of a run's sends under `once` (the `run` an `already_sent` answer names) |
| `GET /api/email/domain?name=<domain>&selector=<selector>` | viewer | The sending domain's check, in plain words |

## Messengers

Each messenger is an app ([apps](../apps.md)): its actions are steps, its triggers in the trigger window's app tile, and
its README says how to sign in and what each needs. An approval or a form step can ask its question in any of them -
or by e-mail - and wait for the answer: see [asking in a messenger](forms.md).

- **Discord** (a bot, or a channel's webhook): send to a channel, reply, edit, react, start a thread, list a server's
  channels, give or take a member's role. **A slash command or a button used** takes interactions at the workflow's
  address, each checked with Discord's Ed25519 signature; Discord's check is answered, and each command is answered
  at once that the bot is thinking - the workflow then answers with **Answer a slash command or a button**.
- **Microsoft Teams** (signed in with Microsoft, or a channel's webhook), its own app: send to a channel or a chat,
  reply in a thread, post an Adaptive Card, list teams and channels, read a message. **A new message in a channel or
  a chat** subscribes the workflow's address with Microsoft Graph as it is made live, answers Graph's check, checks
  each notification's secret, renews the subscription every 20 minutes (once in a cluster) and deletes it as the
  workflow is made a draft.
- **Slack**: send (Block Kit too), reply in a thread, update, delete, react, upload a file (a run's, or text), open a
  direct message, list channels, find a person by email, schedule a message; a channel's messages polled, or as they
  come through the Events API.
- **WhatsApp** (Cloud API): text, templates with their values, pictures, documents, video and sound, reply buttons
  and lists, marking a message read; new messages as Meta sends them.
- **Telegram**: messages, photos and documents with buttons under them, audio for the chat's music player and voice
  messages (a run's file, an address or a file_id), edits, answers to a button press; a trigger
  for messages, and one for messages and button presses together.
- **Google Chat** (a space's webhook, or a person's sign-in): messages, replies in a thread, cards.
