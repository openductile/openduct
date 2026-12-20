# Amazon SES

Email sent through [Amazon SES](https://aws.amazon.com/ses/) from your own AWS account: written out or from one of
your SES templates, to one person or many; the account's suppression list read and changed; and what became of each
email - delivered, bounced, complained about - as it happens.

## Source

Written by hand from the Amazon SES API v2 reference, read on 2026-12-14
(<https://docs.aws.amazon.com/ses/latest/APIReference-V2/>): `SendEmail`, `SendBulkEmail`,
`GetSuppressedDestination`, `ListSuppressedDestinations`, `PutSuppressedDestination` and
`DeleteSuppressedDestination`; and SES's event publishing format, as an EventBridge rule hands it on. Labels and
descriptions are our own words.

## Signing in

**An access key** of an IAM user or role of your own, allowed `ses:SendEmail`, `ses:SendBulkEmail` and the
suppression list's actions (`ses:GetSuppressedDestination`, `ses:ListSuppressedDestinations`,
`ses:PutSuppressedDestination`, `ses:DeleteSuppressedDestination`) - only those a workflow needs - and the region
your SES identities are in. Each request is signed with AWS Signature Version 4; the secret is never sent. Temporary
keys give their session token too. For email events, a token of your own for the `X-OpenDuct-Token` header.

## Actions

- **Send an email** (`send_email`, the default): from an address or domain verified in SES, to up to 50 people
  across To, Cc and Bcc; text, HTML or both, with files (`attachments`), or one of your SES templates with its
  values. A configuration set says where its events go, tags tell them apart. Gives back its `MessageId`. Marked as
  sending email: an `email` step `via: ses` uses it (docs/studio/email-and-messengers.md).
- **Send an SES template to many** (`send_bulk`): one template to up to 50 people in one call, each with their own
  values; each answered, with its status and `MessageId`, in the same order.
- **Read an address on the suppression list** (`get_suppressed`), **List the suppression list**
  (`list_suppressed`), **Add an address to the suppression list** (`put_suppressed`), **Take an address off the
  suppression list** (`delete_suppressed`): the account-level list SES keeps by itself, of `BOUNCE` and
  `COMPLAINT`.

A refused email - a sender not verified, an account still in the sandbox sending to an address not verified -
fails the step in SES's words.

## Triggers

- **An email delivered, bounced, complained about, delayed, opened or clicked** (`email_event`): each event a
  configuration set publishes to Amazon EventBridge, handed on by a rule to the workflow's address through an API
  destination whose connection sends the credential's token in `X-OpenDuct-Token` (a delivery without it is
  refused); in the shape every provider's delivery event has - `event` (sent, delivered, delayed, bounced,
  soft_bounced, complained, unsubscribed, opened, clicked or other), `to`, `message_id`, `provider`, `reason`, `at` -
  and SES's own as `record`. A bounce SES calls `Transient` or `Undetermined` comes as `soft_bounced`.

## Not done

- Events through Amazon SNS. SNS signs each message with a certificate it names by address, to be fetched and
  checked as each delivery arrives, and a subscription is confirmed by visiting the address its first message
  carries: OpenDuct's webhook triggers check a delivery against what the credential holds, and answer it, so an SNS
  subscription is neither checked nor confirmed yet. EventBridge carries the same events, checked by a token.
- Raw MIME messages, contact lists and topics, identities and configuration sets managed, templates managed,
  dedicated IPs, and statistics.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (added 2026-12-14): `tests/`, with made-up keys and data - an email sent (its Signature Version 4
`authorization` worked out by a signer written apart from OpenDuct's, as AWS's documentation gives it), one from a
template, a template to two people with one refused, an address on the suppression list read (its `@` signed as
sent), one not on it, the list over two pages, an address added and one taken off, a refusal in SES's words; and
email events: a hard bounce, a transient one, a complaint, one not asked for, and one without the token, refused.

```sh
openduct app check apps/amazon_ses --bar 80
openduct app test apps/amazon_ses
```
