# LibreChat

The agents of a [LibreChat](https://www.librechat.ai) server of your own, asked from a workflow: a message answered
by an agent with its instructions, tools and files, and the agents a key may call.

## Source

Written by hand from LibreChat's documentation of its Agents API (Beta),
<https://www.librechat.ai/docs/features/agents_api>, read on 2026-12-19 (in
<https://www.librechat.ai/llms-full.txt>), with the Open Responses reference
(<https://www.openresponses.org/reference>) for the fields of a request and an answer. Labels and descriptions are
our own words.

## Signing in

- **The server's address**, such as `https://chat.example.com` (no `/api` after it).
- **An Agent API key**: in LibreChat, **Settings**, **Data & Privacy**, **Agent API Keys**, **Manage**, **Create API
  Key**. It is shown once. It is sent as `Authorization: Bearer ...`.

An admin must first give your role the Remote Agents permissions (admins have them). A key acts as you: it calls
the agents you own or may share, and other people's only when their owner gave you **Remote Access** in the Agent
Builder.

## Actions

- **Ask an agent** (`respond`): `model` is the agent's id (`agent_...`, under Advanced Settings in the Agent
  Builder), `input` the message. The text is in the answer's `output`, in each message item's `content`.
- **Look up an answer** (`get_response`).
- **Ask an agent with a conversation** (`chat`): `messages` in the OpenAI Chat Completions format; the reply is in
  `choices`.
- **List the agents this key may call** (`list_agents`, what Check asks), **Look up an agent** (`get_agent`).

## Limits

- **The Agents API is in beta**: LibreChat's documentation says its addresses and formats may still change.
- **Only agents.** LibreChat documents no API for its ordinary conversations, messages or model endpoints, so the
  earlier actions on them (`send_message`, `list_conversations`, `get_messages`, `list_models`,
  `delete_conversation`) are gone.
- An answer comes whole, not as a stream. The documentation's Chat Completions examples stream; that a request
  with `stream: false` is answered whole is the format's rule, not something its page shows.
- The page shows no answer of the two agent lists and no refusal's body: those actions give LibreChat's answer as
  it is, and a refused step says the status and whatever words come.
- A tool that needs a person's approval is blocked for a request through the API.
- Function tools of your own, background answers, Agent Events and the Agent Management API (which signs in with
  machine OIDC tokens) are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action and a refusal (401, with no body), at an example address. The answer
to `respond` is shaped as the Open Responses reference gives it, the one to `chat` as an OpenAI chat completion;
the two agent answers are examples, since the documentation shows none.

```sh
openduct app check apps/librechat --bar 80
openduct app test apps/librechat
```
