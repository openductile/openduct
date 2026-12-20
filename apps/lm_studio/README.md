# LM Studio

The models on your own machine through [LM Studio](https://lmstudio.ai)'s local server: an answer from one,
embeddings, and the models themselves - listed, loaded into memory, unloaded and downloaded.

## Source

Written by hand from LM Studio's documentation (<https://lmstudio.ai/docs/developer>, read on 2026-12-19 from its
source, `lmstudio-ai/docs`): the REST API pages at <https://lmstudio.ai/docs/developer/rest> - Chat with a model
(`POST /api/v1/chat`), List your models (`GET /api/v1/models`), Load a model, Unload a model, Download a model and
Get download status - with Authentication (API tokens), Streaming events (the error object) and OpenAI Compatibility
Endpoints (`POST /v1/chat/completions`, `POST /v1/embeddings`). The `/api/v1` addresses need LM Studio 0.4.0 or
newer. Labels and descriptions are our own words.

## Signing in

Start the server (the Developer tab's "Start server", or `lms server start`) and give its address -
`http://localhost:1234` by default. The server asks for no token unless **Require Authentication** is on under
Developer > Server Settings; then make a token under **Manage Tokens** and give it. It is sent as
`Authorization: Bearer ...`; with no token, nothing is sent.

The models are also reached as an **AI credential**: LM Studio is one of the services an AI credential starts from,
so a workflow's AI steps need no action of this app. This app adds what those steps do not do - LM Studio's own chat
(with its plugins and MCP servers, and conversations kept on the server) and the models' management.

## Actions

- **Ask a model** (`chat`): LM Studio's own chat; `output` holds its messages, `stats` the tokens, `response_id`
  what a later message follows.
- **Ask a model (chat completions shape)** (`chat_completions`), **Embed text** (`embed`): the OpenAI shapes.
- **List models** (`list_models`): what is on the machine and what is loaded. This is what Check asks.
- **Load a model** (`load_model`), **Unload a model** (`unload_model`).
- **Download a model** (`download_model`), **Download status** (`download_status`).

## Not done

- Streaming, pictures in a message, `/v1/responses`, `/v1/completions`, `/v1/decisions`, the Anthropic-compatible
  addresses, and the older `/api/v0` addresses.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges only (added 2026-12-19): `tests/`, the documentation's sample answers where it gives one (models,
load, unload, download, download status, a chat's shape), made-up answers in the OpenAI shapes for the two
compatible actions, and a refusal - the error object is the one the Streaming events page gives; that a plain
request's refusal has the same shape, and its status, are not shown in the documentation.

```sh
openduct app check apps/lm_studio --bar 80
openduct app test apps/lm_studio
```
