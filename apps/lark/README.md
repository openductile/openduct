# Lark

Messages to [Lark](https://www.larksuite.com/) (or Feishu) groups through their custom bots: one credential holds
all your groups' bots, and each message picks its group by name - so a workflow can work out which group a message
belongs in.

## Source

Written by hand from Lark's custom bot guide, "Custom bot usage guide"
(<https://open.larksuite.com/document/client-docs/bot-v3/add-custom-bot>, updated 2025-10-30), read on 2026-12-04: a
group's custom bot takes `POST https://open.larksuite.com/open-apis/bot/v2/hook/<token>` (`open.feishu.cn` for
Feishu) with `{"msg_type": "text", "content": {"text": ...}}` or a rich text `post` with a title, text and links; it
answers `{"code": 0, "msg": "success"}`, or a code and a message (9499 Bad Request, 19024 Key Words Not Found, 19022
for an address not allowed, 19021 for a signature that does not match, 11232 when sending too fast); a bot takes 100
messages a minute and 5 a second, each at most 20 KB. Labels and descriptions are our own words.

## Signing in

In each Lark group: **Settings** → **Bots** → **Add Bot** → **Custom Bot**; copy its webhook address. The credential
lists them all, as `name=address`, separated by commas or one to a line - for example
`ops-berlin-urgent=https://open.larksuite.com/open-apis/bot/v2/hook/...`. Names are yours to choose (letters in either
case match). Pick **Feishu groups' custom bots** for Feishu.

In a bot's security settings, a keyword or an IP allowlist works with this app; **signature verification does not**
(the app does not sign), so leave it off.

## Actions

- **Post in a group** (`send`): plain text, or - given a title - a rich text post with the title, the text and a
  link under it. A group whose name is not in the credential is refused by Lark.

## Not done

- Signed requests, cards, pictures and mentions; reading messages and managing groups (they need a Lark app, not a
  custom bot).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a message to one group of two, a
post with a title and a link to a Feishu group written on its own line, and a refusal for a missing keyword.

```sh
openduct app check apps/lark --bar 80
openduct app test apps/lark
```
