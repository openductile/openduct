# ManyChat

Your ManyChat contacts on Instagram, Messenger, WhatsApp and Telegram: found by email, phone, name or a field of
yours, read, tagged, their fields set, and messages or your automations sent to them.

## Source

Written by hand from ManyChat's API description for an account's API key (<https://api.manychat.com/swagger>, the
Page API's OpenAPI, read 2026-12-04) and its Dynamic Block reference for Instagram, WhatsApp and Telegram
(`manychat/dynamic_block_docs`, version v2, the format of a message). Labels are our own words.

## Signing in

- **API key**: in ManyChat, **Settings > API** (where your plan offers it); sent as a bearer token. A key belongs to
  one ManyChat account (one Page or Instagram account and its contacts).

ManyChat offers no OAuth for every developer: an API key it is.

## Actions

- **Send a message** (`send_text`, the default): text to a contact on their `channel` - `instagram`, `whatsapp`,
  `telegram`, or Messenger when empty. Outside the 24 hours after their last message, Messenger needs a
  `message_tag`, and ManyChat refuses others in its own words.
- **Start an automation for a contact** (`send_flow`): one of your automations, by its `ns` (List automations).
- **Read a contact** (`get_subscriber`), **Find a contact by email or phone** (`find_by_email_or_phone`), **Find
  contacts by name** (`find_by_name`), **Find contacts by a field** (`find_by_field`, text and number fields): each
  contact's names, email, phone, Instagram id (`ig_id`) and username, tags, fields, last message and its time, and the
  address of their chat in ManyChat.
- **Tag a contact**, **Take a tag off a contact**, **Set a contact's field** (`add_tag`, `remove_tag`, `set_field`):
  by name.
- **List automations** (`list_flows`) and **List tags** (`list_tags`).

ManyChat's API has no way to find a contact by their Instagram id: a workflow that starts from an Instagram message
or comment answers through the **Instagram** app, or finds the ManyChat contact by an email or phone it knows, or by
a field of yours that holds the Instagram id.

## Not done

- Making contacts, making and removing tags and fields, account fields, growth tools and one-time notifications.
- ManyChat's own requests out to a workflow (its External Request action): a workflow's webhook trigger takes them.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a contact read and found by email,
name and field, a message and an automation sent, a tag added and taken off, a field set, automations and tags listed, a
message refused after 24 hours (ManyChat's code 3011) and a refusal with details.

```sh
openduct app check apps/manychat --bar 80
openduct app test apps/manychat
```
