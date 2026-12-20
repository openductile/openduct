# llama.cpp server

Your own [llama.cpp](https://github.com/ggml-org/llama.cpp) server (`llama-server`): an answer or a completion from
the model it runs, embeddings, a text counted in the model's tokens, and the server's health, settings and slots.

## Source

Written by hand from llama-server's documentation - the README of `tools/server` in `ggml-org/llama.cpp`,
<https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md>, read on 2026-12-19: `GET /health`,
`POST /completion`, `POST /tokenize`, `POST /apply-template`, `GET /props`, `GET /slots`, `GET /v1/models`,
`POST /v1/chat/completions`, `POST /v1/embeddings`, `--api-key`, and API errors. For the two OpenAI-compatible
answers the README points to OpenAI's reference, and so do the recordings. Labels and descriptions are our own words.

## Signing in

Give the server's address. `llama-server` listens on `127.0.0.1`, port `9931` by default in the documentation read
(`http://localhost:9931`); its Docker examples, and older builds, use `8080`. When the server was started with
`--api-key` (or `--api-key-file`), give one of its keys: it is sent as `Authorization: Bearer ...`; with no key,
nothing is sent. `/health` asks for no key.

The model itself is also reached as an **AI credential**: llama-server speaks the chat completions API, so an AI
credential with the server's address (`http://localhost:9931/v1`) sends a workflow's AI steps to it. This app adds
what those steps do not do: llama.cpp's own completion (grammars, JSON schemas), tokens counted, the chat template
applied, and the server's health, settings and slots.

## Actions

- **Ask the model** (`chat`), **Embed text** (`embed`): the OpenAI shapes.
- **Continue a text** (`complete`): llama.cpp's own `/completion` - `content`, `stop_type`, `tokens_evaluated`,
  `timings`; `grammar` and `json_schema` hold the answer to a form.
- **Count a text's tokens** (`tokenize`): the tokens and their `count`.
- **Write messages as the model's prompt** (`apply_template`).
- **List models** (`list_models`), **The server's settings** (`props`, what Check asks),
  **What the server is doing** (`slots`), **Is the model ready** (`health`).

## Not done

- Streaming, pictures and sound in a message, `/detokenize` (the README shows no answer for it), `/embedding` and
  `/embeddings` (llama.cpp's own forms), `/reranking`, `/infill`, `/tts`, `/v1/responses`, the Anthropic-compatible
  addresses, LoRA adapters, saving and restoring a slot, and the router's `/models` (several models at once).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges only (added 2026-12-19): `tests/`, the README's sample answers where it gives one (health and a
server still loading, tokens, models, settings, slots, a wrong key), and made-up answers in the shapes it describes
for the rest.

```sh
openduct app check apps/llama_cpp --bar 80
openduct app test apps/llama_cpp
```
