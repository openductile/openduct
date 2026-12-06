# Mem0

Memories kept for each user of an assistant in [Mem0](https://mem0.ai)'s platform: added, searched by meaning, and
forgotten when a person asks.

## Source

Written by hand from Mem0's API reference, <https://docs.mem0.ai/api-reference>, read on 2026-12-04: Add Memories
(`/v3/memories/add/`), Search Memories (`/v3/memories/search/`) and Delete Memories (`/v1/memories/`). Labels and
descriptions are our own words.

## Signing in

- **A Mem0 API key** (`mem0`): made in Mem0's dashboard under API Keys; sent as `Authorization: Token <key>`.
  The memories belong to the key's project.

## Actions

- **Add memories** (`add_memories`): memories for a user (or an agent) from messages, each with its role and content.
  With `infer: false` each message is kept as it is, and the answer lists what was added; otherwise Mem0's own model
  reads the messages and picks out what to remember, in the background (the answer is an event id, `PENDING`) - the
  messages then go to Mem0's model.
- **Search memories** (`search_memories`): a user's memories closest in meaning to the words given, the closest first,
  each with its score; `top_k` (10) and `threshold` (0.1) as Mem0 has them.
- **Forget a user's memories** (`forget_user`): deletes every memory of one user, in the background. A user id of `*`,
  which Mem0 reads as every user, is never sent: such a request goes with no user and Mem0 refuses it.

## Not done

Updating or deleting one memory, memory history, entities, exports, webhooks, and the self-hosted server (its own
API differs).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, an add read by Mem0's model, and two refusals, with
made-up data.
