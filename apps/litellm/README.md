# LiteLLM

Your [LiteLLM](https://docs.litellm.ai) proxy, the gateway that puts many models behind one address with keys, teams
and budgets: what a team or a key has spent against its budget, and when the budget starts again.

## Source

Written by hand from LiteLLM's documentation, read on 2026-12-04: Virtual Keys (spend tracking: `/key/info` and
`/team/info`, the sample answer) at <https://docs.litellm.ai/docs/proxy/virtual_keys>, and Team Budgets (`spend`,
`max_budget`, `budget_duration` and `budget_reset_at` under `team_info`; the `budget_exceeded` error, 422 by default)
at <https://docs.litellm.ai/docs/proxy/team_budgets>. Labels and descriptions are our own words.

## Signing in

Give your proxy's address (`https://llm.example.com`) and a key that may read spend - the master key, or the key of
an admin of the team. It is sent as `Authorization: Bearer ...`.

The models themselves are reached as an **AI credential**: LiteLLM speaks the chat completions API, so an AI
credential with the proxy's address and a team's virtual key sends a workflow's AI steps through it, on that team's
budget.

## Actions

- **A team's spend and budget** (`team_info`): spend so far in USD, `max_budget`, `budget_duration`,
  `budget_reset_at`, its name (`team_alias`) and models.
- **A key's spend and budget** (`key_info`): the same for one virtual key, with its team and expiry.

## Not done

- Making and changing keys, teams, users and budgets; spend logs.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a team's spend, a key's spend (the
documentation's sample answer), and a refusal.

```sh
openduct app check apps/litellm --bar 80
openduct app test apps/litellm
```
