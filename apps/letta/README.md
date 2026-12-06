# Letta

Stateful agents in [Letta](https://www.letta.com), on Letta Cloud or your own server: agents found by their tags, and
a block of their core memory rewritten, so what they know stays up to date.

## Source

Written by hand from Letta's API reference, read on 2026-12-04 (the Markdown pages of
<https://github.com/letta-ai/letta-docs-md>, shown at <https://docs.letta.com/api-reference>): List Agents
(`GET /v1/agents/` with `tags`, `limit` and the `after` cursor; a list of agents) and Update Block For Agent
(`PATCH /v1/agents/{agent_id}/core-memory/blocks/{block_label}` with `value`), sent with `Authorization: Bearer` to
`https://api.letta.com` or your own server. Labels and descriptions are our own words.

## Signing in

**An API key** from Letta Cloud (Settings → API keys). For your own Letta server, give its address
(`https://letta.example.com`) and the key it is set up with.

## Actions

- **Find agents by tag** (`find_agents`): those carrying a tag (`hubspot-account`), optionally of one name, with their
  id, name, tags and description; every page, up to 500.
- **Rewrite a memory block** (`update_memory_block`): one block of an agent's core memory, by its label, given a new
  value - the whole of it, within the block's character limit. The block must already be on the agent.

## Not done

- Sending messages to agents, making agents and blocks, archival memory, tools.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - agents found by a tag, a block
rewritten on one's own server, and a refusal in Letta's words.

```sh
openduct app check apps/letta --bar 80
openduct app test apps/letta
```
