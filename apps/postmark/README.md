# Postmark

Emails sent through [Postmark](https://postmarkapp.com): written out, or made from one of your Postmark templates
(receipts, password resets, welcomes), each sent email read back with what happened to it, and bounces listed - such
as each receipt your shop sends logged, and marked delivered or bounced.

## Source

Written by hand from Postmark's API reference, read on 2026-12-04: the overview
(<https://postmarkapp.com/developer/api/overview>: the `X-Postmark-Server-Token` header and the `{ErrorCode, Message}`
refusals), the Email API (`POST /email`), the Templates API (`POST /email/withTemplate`, `GET /templates`), the
Messages API (`GET /messages/outbound/{messageid}/details`) and the Bounce API (`GET /bounces`). Labels and
descriptions are our own words.

## Signing in

**A server's API token**: in Postmark, **Servers → your server → API Tokens**. It sends from that server only, and
only from addresses or domains confirmed under **Sender Signatures**.

## Actions

- **Send an email** (`send_email`, the default): text, HTML or both, to up to 50 people across To, Cc and Bcc, with a
  tag and details of your own (`metadata`) kept with it; gives back its `MessageID`.
- **Send an email from a template** (`send_with_template`): by the template's alias or id, filled in with the values
  given (`model`).
- **Read a sent email** (`get_message`): its status and recipients, and its events since - `Delivered`, `Bounced`,
  `Opened`, `LinkClicked`, `Transient`, `SubscriptionChanged`.
- **List bounces** (`list_bounces`): of one kind, address, tag or email; up to 10,000 (Postmark's limit).
- **List templates** (`list_templates`).
- **Send emails in one batch** (`batch_email`): up to 500 in one call, each as Send an email sends it; each answered,
  taken or refused, in the same order.

Both send actions may carry files (`attachments`: Name, Content in Base64, ContentType), and are marked as sending
email: an `email` step `via: postmark` uses them, sent once with `once`, and an address on the workspace's
suppression list is left out (docs/studio/email-and-messengers.md).

A refused email - an address Postmark stopped sending to, a sender not confirmed - fails the step in Postmark's words.

## Triggers

- **An email delivered, bounced, complained about, opened or clicked** (`delivery_event`): each event of a message
  stream as Postmark posts it, in the shape every provider's delivery event has - `event` (delivered, bounced,
  soft_bounced, complained, unsubscribed, opened, clicked or other), `to`, `message_id`, `provider`, `stream`,
  `reason`, `at` - and Postmark's own as `record`. Postmark tests a webhook before it saves it, so it is made in
  Postmark's pages, by hand: the stream's **Webhooks → Add webhook**, with the header `X-OpenDuct-Token` set to the
  credential's webhook token (a delivery without it is refused).

## Not done

- Inbound emails, Postmark's own suppressions, message streams, servers and domains managed, and statistics.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - an email sent, an email sent from
a template, a sent email read back, bounces listed, templates over two pages, and a refusal in Postmark's words; and
(added 2026-12-14) a batch with one refused, and delivery events: a hard bounce, a complaint, a delivery, and one
without the token, refused.

```sh
openduct app check apps/postmark --bar 80
openduct app test apps/postmark
```
