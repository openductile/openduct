# LINE

Messages to people, groups and all the friends of a [LINE](https://line.me) Official Account, answers to what they
write, and their profiles - LINE's Messaging API.

Written by hand from LINE's own API descriptions, `messaging-api.yml` and `webhook.yml` of
<https://github.com/line/line-openapi> at commit `967498a4e192914679ad0571d5845b29aa9755de` (Apache-2.0 licence,
fetched 2026-11-28), and its API reference, <https://developers.line.biz/en/reference/messaging-api/>. The labels and
descriptions are our own words.

## Signing in

- **A channel access token** (`line`): in the [LINE Developers console](https://developers.line.biz/console/), the
  Messaging API channel of the Official Account. Its **Messaging API** tab gives a long-lived channel access token,
  sent as `Authorization: Bearer`. To take what LINE sends in (the triggers), also give the **channel secret** from
  the **Basic settings** tab.

## Actions

- **Send**: a text (`send_message`, the default), a picture by its address (`send_image`), up to five messages of
  any kind as LINE writes them - stickers, places, buttons, Flex layouts (`send_messages`); to one person, group or
  room. The same text to several people (`send_to_many`) or to all friends (`broadcast`).
- **Answer a message** (`reply`): with the reply token that came with it. Answers are free; the other sends count
  toward the month's messages.
- **Show that an answer is coming** (`show_typing`).
- **People and groups**: a person's profile (`get_profile`), friends' ids (`list_followers`), a group (`get_group`),
  its size (`count_group_members`), its members (`list_group_members`, `get_group_member`), leave it (`leave_group`).
  The lists of ids are for verified and premium accounts.
- **The account** (`get_account`), the month's limit (`get_quota`) and what is used of it (`get_quota_used`).

## Triggers

LINE sends every event of a channel to one address, signed with the channel secret (`x-line-signature`: HMAC-SHA256
of the body, in base64). Put the workflow's address as the channel's **Webhook URL** (Messaging API tab) and turn
**Use webhook** on.

- **A message received** (`message_received`): each message, with its `replyToken` and who wrote it (`source`).
- **A new friend** (`new_friend`): each person who adds or unblocks the account.
- **Anything LINE sends** (`event`): every event - for several workflows' worth of one channel, branch on `type`.

LINE's own check of the address (a signed delivery with no events) is answered, and runs nothing.

## Not done

- A received picture's, video's or file's bytes (`api-data.line.me`), and uploading rich menu pictures.
- Rich menus, audiences and narrowcasts, coupons, memberships, insight (statistics), LIFF, LINE Login.
- Rooms (multi-person chats without a group) beyond sending to them; setting the webhook address through the API.
- Sign-in with a short-lived or stateless channel access token made from the channel's id and secret.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API descriptions with made-up values (`tests/`): each action, a list over two pages,
two refusals in LINE's words (400), and deliveries signed as LINE documents (computed apart from OpenDuct): a message, a
new friend, the address check, and a forged one refused.

```sh
openduct app check apps/line --bar 80
openduct app test apps/line
```
