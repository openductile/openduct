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

A refused email - an address Postmark stopped sending to, a sender not confirmed - fails the step in Postmark's words.

## Triggers

None. Postmark's webhooks are tested by Postmark before it saves them (it posts a sample of each event and expects
each answered), which a workflow being turned on cannot promise; **Read a sent email** and **List bounces** on a
schedule give the same news.

## Not done

- Attachments, batches of up to 500 emails, inbound emails, suppressions, message streams, servers and domains
  managed, and statistics.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - an email sent, an email sent from
a template, a sent email read back, bounces listed, templates over two pages, and a refusal in Postmark's words.

```sh
openduct app check apps/postmark --bar 80
openduct app test apps/postmark
```
