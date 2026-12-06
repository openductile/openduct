# Typebot

Chatbots built in [Typebot](https://typebot.com): workspaces and bots listed, the chats people had with a bot (its
results) found and read with what they answered and the variables collected, a chat's transcript read, and a run for
each chat finished.

## Source

Written by hand from Typebot's Builder API description, <https://docs.typebot.com/openapi/builder.json> (version
1.0.0), its "Authentication" and "How-to" pages (<https://docs.typebot.com/api-reference/authentication.md>,
<https://docs.typebot.com/api-reference/how-to.md>), and the Set variable block's Result ID
(<https://docs.typebot.com/editor/blocks/logic/set-variable.md>), all read on 2026-12-04. Labels and descriptions are
our own words.

## Signing in

**An API token**: in Typebot, **Settings & Members** → **My account** → **API tokens** → **Create**. For a Typebot of
your own, its builder's address (such as `https://typebot.example.com`); Typebot's cloud when empty.

## Actions

- **List workspaces** (`list_workspaces`) and **List bots** (`list_bots`): the ids the other actions need.
- **Find chats** (`find_chats`): a bot's results, newest first, from today up to all time, in a time zone; up to 1,000.
- **Get a chat** (`get_chat`): one result - what the person answered and the variables collected. A bot can keep its
  Result ID in a variable (Set variable → Result ID) and send it on, so a workflow can read the chat later.
- **Get a chat's transcript** (`get_transcript`): what the bot and the person said, in order.

## Triggers

- **A chat finished** (`chat_finished`): Typebot sends no events of its own (a bot's HTTP request block sends what
  its maker writes, unsigned), so the bot's results of the last 7 days are read every 5 minutes; a chat that reached
  its end, not seen before, starts a run.

## Not done

- Making, changing, publishing or deleting bots, folders and workspaces; deleting results; the chat API (starting and
  continuing a chat from elsewhere); files uploaded in a chat.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - workspaces and bots listed,
today's chats over two pages, a chat and its transcript read, a refusal in Typebot's words from a Typebot of one's own,
and the trigger's first poll and a later one where only the finished chat runs.

```sh
openduct app check apps/typebot --bar 80
openduct app test apps/typebot
```
