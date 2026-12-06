# Flowise

Ask a chatflow or agentflow in your own [Flowise](https://flowiseai.com) - with the conversation so far - and get its
answer, to show in a chat, a form's follow-up, a ticket or a message.

## Source

Written by hand from Flowise's docs: the [Prediction API](https://docs.flowiseai.com/using-flowise/prediction) and
[chatflow-level authorization](https://docs.flowiseai.com/configuration/authorization/chatflow-level), read
2026-12-04. Labels and descriptions are our own words.

## Signing in

Flowise runs on your own server (or Flowise Cloud): each credential gives its address and the API key the flow is
protected with - in Flowise, the flow's **API Key** setting, under its configuration. The key is sent as
`Authorization: Bearer <key>`. A flow left public needs no key, but anyone with its ID may then use it: protect it.

A Flowise on your own network is reached only when OpenDuct is started with `--allow-private-network`.

## Actions

- **Ask a flow** (`ask`): the question, and the conversation before it (`history`: each turn's `role` -
  `userMessage` or `apiMessage` - and `content`), sent to the flow; the answer's `text`, with `chatId` and
  `chatMessageId`. `session_id` keys the flow's own memory instead, and works only when the flow's security
  settings allow overriding its configuration.

## Triggers

None.

## Not done

- Streaming the answer as it is written, files and images sent with a question, form inputs of agentflows, and
  resuming a flow that stopped for a person's approval.
- Managing chatflows, document stores and variables (the Flowise API's admin side).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): made-up values in the shape Flowise's docs give.

```sh
openduct app check apps/flowise --bar 80
openduct app test apps/flowise
```
