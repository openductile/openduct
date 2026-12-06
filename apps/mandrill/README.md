# Mandrill

Transactional email with [Mandrill](https://mailchimp.com/features/transactional-email/), which Mailchimp now calls
Mailchimp Transactional: sending, what became of each message, templates, and the deny and allow lists.

Hosts, paths and fields come from Mailchimp's own API description,
<https://github.com/mailchimp/mailchimp-client-lib-codegen/blob/74feb256f8ba/spec/transactional.openapi.json>
(Mailchimp Transactional API 1.4.0, OpenAPI 3.1; fetched 2026-11-28). The repository is under Mailchimp's Client
Library License Agreement, not an open licence, so only its facts are used: the labels and descriptions here are our
own. Written by hand. The vendor's API reference: <https://mailchimp.com/developer/transactional/api/>.

## Signing in

- **An API key** (`mandrill`): an API key made in the settings of the Mailchimp Transactional account. Mandrill takes
  it in the body of every request (`key`), where each action puts it; nothing goes in a header.

## Actions

Every request is a POST, as Mandrill's API is made.

- Sending: **Send an email** (`send_email`: to one address or several, with copies), **Send an email from a template**
  (`send_template`). The result has a line for each recipient: sent, queued, scheduled, rejected or invalid.
- Sent messages: **Search sent messages** (`search_messages`), **Look up a sent message** (`get_message`), **Read a
  sent message** (`get_message_content`).
- Scheduled: **List scheduled emails** (`list_scheduled`), **Cancel a scheduled email** (`cancel_scheduled`), **Move a
  scheduled email** (`reschedule`).
- Templates: **List templates** (`list_templates`), **Look up a template** (`get_template`), **Add a template**
  (`add_template`), **Change a template** (`update_template`), **Delete a template** (`delete_template`), **Fill in a
  template** (`render_template`).
- Deny and allow lists: **List the deny list** (`list_rejects`), **Add an address to the deny list** (`add_reject`),
  **Take an address off the deny list** (`delete_reject`), **List the allow list** (`list_allowlist`), **Add an
  address to the allow list** (`add_to_allowlist`), **Take an address off the allow list** (`remove_from_allowlist`).
- Figures: **List tags** (`list_tags`), **List senders** (`list_senders`), **List sending domains**
  (`list_sender_domains`), **List subaccounts** (`list_subaccounts`), **Look up the account** (`get_account`).

## Triggers

- **A new sent message** (`new_message`): each message Mandrill's search newly shows - all, or those that fit some
  words, tags or senders - asked for every five minutes (`POST /messages/search`, up to 1,000 a poll).

## Not done

- Mandrill's own webhooks (sent, opened, clicked, bounced, as they happen). Mandrill signs a delivery over the
  webhook's address followed by each form field's name and decoded value (HMAC-SHA1, base64, in
  `X-Mandrill-Signature`:
  <https://mailchimp.com/developer/transactional/guides/track-respond-activity-webhooks/>), and its body is a form
  (`mandrill_events=...`). OpenDuct checks a signature over the body as it came, so it cannot check this one; the
  trigger polls instead.
- Attachments and inline images, values for each recipient (`merge_vars` by recipient, `recipient_metadata`), raw MIME
  messages, text messages (SMS), Mailchimp marketing templates, inbound mail, dedicated IPs, exports, tracking
  domains, metadata fields and the time series.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API description's requests and answers (`tests/`), with made-up people on reserved
domains. The words of the recorded refusals are made up in the shape the description gives.

```sh
openduct app check apps/mandrill --bar 80
openduct app test apps/mandrill
```
