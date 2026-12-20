# OpenRouter

[OpenRouter](https://openrouter.ai) puts many models behind one key: an answer from any of them, the models on offer
with their prices, what a key has spent, and what one answer cost.

## Source

Written by hand from OpenRouter's documentation, read on 2026-12-19: the API Reference overview (the bearer key,
`POST /api/v1/chat/completions`) at <https://openrouter.ai/docs/api-reference/overview>, Errors
(`{error: {code, message, metadata}}`) at <https://openrouter.ai/docs/api-reference/errors>, Limits (`GET /api/v1/key`)
at <https://openrouter.ai/docs/api-reference/limits>, Get credits at
<https://openrouter.ai/docs/api-reference/credits/get-credits>, Get a generation at
<https://openrouter.ai/docs/api-reference/get-a-generation> and List models at
<https://openrouter.ai/docs/api-reference/models/get-models>. Labels and descriptions are our own words.

## Signing in

Make an API key under **Keys** at openrouter.ai (`sk-or-...`). It is sent as `Authorization: Bearer ...`.

The models themselves are also reached as an **AI credential**: OpenRouter is one of the services an AI credential
starts from, so a workflow's AI steps (Ask AI, classify, extract, agents) need no action of this app. This app is for
what those steps do not do: listing models and prices, reading a key's spend and the account's credits, and asking
what one answer cost.

## Actions

- **Ask a model** (`chat`): messages to a model of your choice, with fallback models and provider preferences; the
  answer in the chat completions shape, with `usage` (tokens and `cost` in credits).
- **List models** (`list_models`): id, name, context length, prices per token, searched or filtered.
- **What this key has spent** (`key_info`): limit, what is left, usage in all and by day, week and month.
- **The account's credits** (`credits`): bought and used. An organisation's account needs a management key.
- **What an answer cost** (`get_generation`): one answer's record by its `gen-...` id.

## Not done

- Streaming (an answer comes whole), embeddings, the Responses API, making and changing keys, guardrails.
- App attribution headers (`HTTP-Referer`, `X-OpenRouter-Title`).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges only (added 2026-12-19): `tests/`, with made-up data in the shapes the documentation gives - an
answer, the models, a key's spend, the credits (the documentation's sample answer), one answer's cost, and a refusal
(402; the shape is the documentation's, the words are an example).

```sh
openduct app check apps/openrouter --bar 80
openduct app test apps/openrouter
```
