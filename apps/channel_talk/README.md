# Channel Talk

Customer conversations in [Channel Talk](https://channel.io): chats listed, messages sent as a bot, a customer
looked up and changed, and team members listed.

## Source

Written by hand from Channel Talk's API reference at <https://api-doc.channel.io/> (the documentation
<https://developers.channel.io/en> names for the Open API), read on 2026-12-19 as its OpenAPI description,
"Channel API" version 2026-06-01, at <https://api-doc.channel.io/docs/openapi.en.yaml>. Labels and descriptions
are our own words.

## Signing in

In the Channel desk, under **Settings**, **API Key management**, create a credential: an **Access Key** and an
**Access Secret**. They are sent as the headers `x-access-key` and `x-access-secret`. Every request also names
the API's version by date, `Channel-Version: 2026-06-01`, the version this app was written against.

## Actions

Lists follow Channel Talk's cursor, 100 a page, up to 1,000 records.

- **List conversations** (`list_conversations`): by `state` (opened, closed, snoozed, queued, initial, missed).
- **Send a message** (`send_message`): plain text in a conversation. Channel Talk sends a message through this
  API as a bot, and requires the bot's name: `bot_name`. `options` takes Channel Talk's message options, such as
  `private` for a note only the team sees.
- **Look up a customer** (`get_user`).
- **Change a customer** (`update_user`): `profile` is merged into the profile there; `tags` (separated by commas)
  are set.
- **List team members** (`list_managers`). What Check asks.

## Limits

- Channel Talk's API has no list of customers: one is looked up by id. The action that listed them was removed.
- Dates come as Channel Talk gives them in this version, as text (`2024-03-29 03:24:30 UTC`).
- Opening, closing, snoozing and assigning a chat, a chat's messages, files and buttons in a message, events,
  groups, campaigns and webhooks are not done.
- A version Channel Talk has retired is answered `410 Gone`; the pinned date then needs changing in the app.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (conversations over two pages by the cursor) and a refusal (422, in
the reference's error shape), with made-up data shaped as the reference's schemas.

```sh
openduct app check apps/channel_talk --bar 80
openduct app test apps/channel_talk
```
