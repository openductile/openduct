# Email and messengers

## A mailbox, over IMAP

Any mailbox - Gmail, Outlook, a host's own - is read, searched and tidied by the **Mailbox** step, and its new mail
starts runs with the **New email** trigger. Sending mail is the **Send an e-mail** step's (SMTP), or Gmail's and
Microsoft 365's apps.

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
- **Telegram**: messages, photos and documents with buttons under them, edits, answers to a button press; a trigger
  for messages, and one for messages and button presses together.
- **Google Chat** (a space's webhook, or a person's sign-in): messages, replies in a thread, cards.
