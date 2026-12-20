# WATI

WhatsApp through WATI: a text or a file sent into an active conversation, an approved template sent to a number, and
conversations and their messages read.

## Source

Written by hand from WATI's API reference (https://docs.wati.io, read 2026-12-19): Authentication, and the V3
operations Send a text message to an active conversation, Send a file message via a url, Send template messages,
List conversations and Get messages, each with the OpenAPI definition its page carries. Labels are our own words.

## Signing in

- **API host**: your workspace's own, the host alone with no tenant id and no `/api`: `live-mt-server.wati.io`
  (global), `eu-api.wati.io`, `ksa-api.wati.io`, or a dedicated host of yours under `wati.io`.
- **API token**: in WATI, **Developers → API keys & agents**, a token made for this use. It is shown once. Give it
  the scopes of what you use: `conversationsv3:write` (texts and files), `messagetemplatev3:write` (templates),
  `conversationsv3:read` (reading), or `api` for all. A token may be made to expire: replace it before then.

## Actions

- **Send a template message** (`send_template`, the default): `to` (the number with its country code, digits only),
  the approved template's name, a `broadcast_name` (required by WATI; it lists the send among its campaigns) and the
  template's fields as `parameters`, a list of `{name, value}`. WATI answers 200 even for a send it did not take: the
  step fails when the answer says `success: false` or the recipient's entry holds errors.
- **Send a text message** (`send_text`): into an active conversation only; `to` is the number or the conversation's
  id.
- **Send a file by its address** (`send_file`): a public address, with a caption if you like.
- **List conversations** (`list_conversations`): newest first, every page of 100 (up to 1,000), of one channel type
  if you say. What Check asks.
- **Read a conversation's messages** (`get_messages`): newest first, up to 500.

An answer means WATI took the message, not that it was delivered: WATI's webhooks tell that.

## Limits

- One recipient a template send (WATI takes up to 10,000); media templates, scheduling, interactive messages,
  contacts, campaigns and WATI's webhooks are not done.
- Instagram, Messenger and TikTok targets (`Channel:Id`) can be given as `to`, but the test-list guard reads `to` as
  a phone number.
- A dedicated API host outside `wati.io` is not reached.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action, a template whose recipient WATI answers with an error, and a refusal
(403), shaped as the reference's examples with made-up data.

```sh
openduct app check apps/wati --bar 80
openduct app test apps/wati
```
