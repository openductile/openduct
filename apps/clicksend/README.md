# ClickSend SMS

[ClickSend](https://www.clicksend.com/) text messages, to most countries: SMS sent now or at a time, from your own
number or a sender name; sent messages looked up with their delivery status; replies read, and a trigger for each;
delivery receipts and the account's balance.

## Source

Written by hand from ClickSend's REST API (v3) reference, <https://developers.clicksend.com/docs/>, and its OpenAPI
files (`_spec/messaging/sms.yaml`, `_spec/accounts/management.yaml`), read on 2026-12-04: basic auth with the user
name and API key on `https://rest.clicksend.com/v3`; `POST /sms/send`; `GET /sms/history`, `/sms/inbound`,
`/sms/receipts/{id}` (paged by `page` and `limit`); `GET /account`; refusals as `{response_code, response_msg}`,
and a message not taken with a status of its own (`INVALID_RECIPIENT`, `INSUFFICIENT_CREDIT` ...). Labels and
descriptions are our own words.

## Signing in

**Your user name and API key**, from ClickSend's **Dashboard → Developers → API Credentials**.

## Actions

- **Send an SMS** (`send_sms`): to a number with its country code, now or at a Unix time, from your number or a
  sender name (a sender name cannot be replied to), with your own reference given back with replies and receipts.
  The step fails when ClickSend did not take the message, with its status.
- **Find sent messages** (`find_sent`): the newest first, by `status:Failed`, `to:+61...` or `message_id:...`,
  between two times, each with its delivery status in words.
- **List replies** (`list_replies`): replies and messages to your numbers not yet marked as read, each with the
  message it answers and your reference.
- **Get a delivery receipt** (`get_receipt`): whether a message reached the phone, by its id.
- **Get the account** (`get_account`): the balance, name, country and default settings.

Replies and receipts are kept to be read only when an inbound rule (or a delivery-report rule) in ClickSend's
dashboard - **Messaging → Settings → Inbound Rules** - has its action set to **Poll**.

## Triggers

- **A reply** (`new_reply`): each reply or message to your numbers, asked for every 5 minutes (with the Poll rule
  above).

## Not done

- MMS, voice, letters, email, fax, contact lists, templates, cancelling scheduled messages, marking replies as read,
  and replies pushed to an address (ClickSend's URL rules).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up numbers - a reminder sent with a
reference, one ClickSend did not take, failed messages over two pages, a reply, a receipt, the account, a wrong key
refused in ClickSend's words, and a new reply picked up by the trigger.

```sh
openduct app check apps/clicksend --bar 80
openduct app test apps/clicksend
```
