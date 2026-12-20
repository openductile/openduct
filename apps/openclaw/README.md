# OpenClaw

The agents of your own [OpenClaw](https://docs.openclaw.ai) Gateway: ask an agent in words, in a conversation it
remembers, and run one of the Gateway's tools.

## Source

Written by hand from OpenClaw's Gateway documentation, read on 2026-12-19:
[OpenAI-compatible Chat Completions](https://docs.openclaw.ai/gateway/openai-http-api) (`POST /v1/chat/completions`,
`GET /v1/models`, the model names that choose an agent, `user` and the `x-openclaw-session-key` and
`x-openclaw-model` headers, the error object), [Tools Invoke](https://docs.openclaw.ai/gateway/tools-invoke-http-api)
(`POST /tools/invoke`, its fields and answers) and the [Gateway](https://docs.openclaw.ai/gateway) page (port 18789,
loopback by default, the token). Labels and descriptions are our own words.

## The Gateway

The Gateway listens on port 18789, on the machine's own address only unless set otherwise
(`openclaw gateway --port 18789`). Asking an agent goes through its Chat Completions endpoint, which is off until
the Gateway's configuration turns it on:

```json5
{ gateway: { http: { endpoints: { chatCompletions: { enabled: true } } } } }
```

Listing agents is served with it. Running a tool (`/tools/invoke`) is always on. An address on your own network is
reached only when OpenDuct was started with `--allow-private-network`.

## Signing in

The Gateway's address (`http://127.0.0.1:18789`) and its token or password (`gateway.auth.token`, or
`OPENCLAW_GATEWAY_TOKEN`), sent as `Authorization: Bearer ...`. OpenClaw's documentation says a valid token gives an
owner's access to the Gateway: keep the Gateway on a private address.

## Actions

- **List agents** (`list_agents`): the names a request chooses an agent with - `openclaw/default`,
  `openclaw/<agent>`. It is what Check asks.
- **Ask an agent** (`ask_agent`): a message to the default agent or a named one, answered when the run is done, in
  the chat completions shape - the agent's words are `choices[0].message.content`. With a `conversation` name (or a
  `session_key` of your own) the same conversation goes on each time; without one every request stands alone. It
  waits up to five minutes.
- **Run a tool** (`invoke_tool`): a tool by its name, with its action (`tool_action`) and `args`, in the agent's
  main session or the one named. The answer is `{ok, result}`.

## Triggers

None: the Gateway's HTTP endpoints send no deliveries.

## Not done

- Streaming, tools of the caller's own and images in a request, embeddings, and the Responses endpoint
  (`/v1/responses`), whose documentation shows no answer.
- The Gateway's other sign-ins (a trusted proxy's identity headers).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-19): `tests/`, with made-up values. The requests are the
documentation's own examples. The documentation shows no successful answer of `/v1/chat/completions` or `/v1/models`
- it says they follow the OpenAI shapes - so those recorded answers are in that shape, and what `sessions_list`
gives is made up. The refusal of a session is in the words the documentation shows.

```sh
openduct app check apps/openclaw --bar 80
openduct app test apps/openclaw
```
