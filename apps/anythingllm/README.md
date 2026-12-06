# AnythingLLM

Questions answered from the documents of an [AnythingLLM](https://anythingllm.com) workspace, with the sources it
used - AnythingLLM on your own server, or the desktop app with its API turned on.

## Source

Written by hand from AnythingLLM's developer API description (Mintplex-Labs/anything-llm, `master`:
`server/swagger/openapi.json`, MIT, read 2026-12-04), which every instance also serves at `/api/docs`: List all
current workspaces (`GET /api/v1/workspaces`) and Chat with a workspace (`POST /api/v1/workspace/{slug}/chat`). The
labels and descriptions are our own words.

## Signing in

**An API key** (`anythingllm`): made in AnythingLLM's settings by someone allowed to (an admin), and given with the
instance's address (`https://anythingllm.example.com`). It is sent as `Authorization: Bearer <key>`.

## Actions

- **Ask a workspace** (`chat`, the default): a message, answered by the workspace's model from its documents -
  only from them in `query` mode (the default here), from them and the model's own knowledge in `chat` mode, or
  `automatic` - with `textResponse` and the `sources` used (each document's `title` and the `chunk` of it). A
  `session_id` of your own keeps one conversation's messages together; `reset` starts it afresh. A chat AnythingLLM
  stops (`"type": "abort"`) fails the step with its reason.
- **List workspaces** (`list_workspaces`): with their ids, names and slugs.

What the message is answered with - the workspace's model, its documents and its settings - is AnythingLLM's: the
message goes to whatever model the workspace uses.

## Triggers

None.

## Not done

- Adding and removing documents, workspaces, threads, users and embeds; the OpenAI-compatible endpoints; streaming.
- Attachments (images and documents sent with a message).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the API description above,
with made-up data.

```sh
openduct app check apps/anythingllm --bar 80
openduct app test apps/anythingllm
```
