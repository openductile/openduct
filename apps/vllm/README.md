# vLLM

Your own [vLLM](https://docs.vllm.ai) server: an answer or a completion from the model it serves, embeddings, a text
counted in the model's tokens, and whether the server is up and what it serves.

## Source

Written by hand from vLLM's documentation, read on 2026-12-19: OpenAI-Compatible Server (`/v1/completions`,
`/v1/chat/completions`, `/v1/embeddings`, `--api-key` and the paths it guards) at
<https://docs.vllm.ai/en/latest/serving/online_serving/openai_compatible_server/>, and Online Serving (`/version`,
`/v1/models`, `/health`, `/tokenize`, `/detokenize`) at <https://docs.vllm.ai/en/latest/serving/online_serving/>.
That page names the last five without their bodies; their shapes are from the code the server is made of
(`vllm-project/vllm`, main, the same day): `entrypoints/serve/tokenize/protocol.py`,
`entrypoints/serve/instrumentator/basic.py` and `health.py`, and `entrypoints/serve/engine/protocol.py` (a model's
card, a refusal). Labels and descriptions are our own words.

## Signing in

Give the server's address (`http://localhost:8000` unless it was started on another port) and, when it was started
with `--api-key` or `VLLM_API_KEY`, that key. It is sent as `Authorization: Bearer ...`; with no key, nothing is sent.
vLLM checks the key only under `/v1` (and `/v2`, `/inference`, `/cohere`): `/health`, `/version`, `/tokenize` and
`/detokenize` answer without one, so keep the server behind your own network.

The model itself is also reached as an **AI credential**: vLLM speaks the chat completions API, so an AI credential
with the server's address (`http://localhost:8000/v1`) sends a workflow's AI steps to it. This app adds what those
steps do not do: tokens counted, the models listed, health and version.

## Actions

- **Ask the model** (`chat`), **Continue a text** (`complete`), **Embed text** (`embed`): the OpenAI shapes.
- **Count a text's tokens** (`tokenize`): `count`, `max_model_len`, `tokens`, and `token_strs` when asked.
- **Turn tokens into text** (`detokenize`).
- **List models** (`list_models`): each with `max_model_len`. This is what Check asks.
- **Is the server up** (`health`), **The server's version** (`version`).

## Not done

- Streaming, the Responses API, transcription and translation (`/v1/audio/...`), rerank, score, classify, pooling.
- Tokens counted for a list of chat messages (`/tokenize` with `messages`), `/tokenizer_info`, `/load`.
- LoRA adapters, sleep mode and the development addresses.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges only (added 2026-12-19): `tests/`, with made-up data in the shapes the documentation and the
code give - one recording an action, a server with no key, and a refusal (404 for a model it does not serve; the
shape is vLLM's, the words are an example).

```sh
openduct app check apps/vllm --bar 80
openduct app test apps/vllm
```
