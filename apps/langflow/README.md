# Langflow

The flows built in your [Langflow](https://www.langflow.org): one run with an input and its answer read, the flows
listed, and files uploaded for a flow to read.

## Source

Written by hand from Langflow's documentation (<https://docs.langflow.org>, read on 2026-12-19 from its source,
`docs/docs/API-Reference` in `langflow-ai/langflow`): Get started with the Langflow API
(<https://docs.langflow.org/api-reference-api-examples>: the `x-api-key` header, `GET /health_check`,
`GET /api/v1/version`), Flow trigger endpoints (<https://docs.langflow.org/api-flows-run>:
`POST /api/v1/run/$FLOW_ID`), Flow management endpoints (<https://docs.langflow.org/api-flows>) and Files endpoints
(<https://docs.langflow.org/api-files>: `/api/v2/files`). That the list of flows comes as a plain list when all are
asked for, and a refusal's `{detail: ...}`, are from its code (`src/backend/base/langflow/api/v1/flows.py`). Labels
and descriptions are our own words.

## Signing in

Give your Langflow's address (`http://localhost:7860` on the machine it runs on) and a Langflow API key, made under
Settings > Langflow API Keys. It is sent in the `x-api-key` header. From Langflow 1.5, most of the API asks for one.

## Actions

- **Run a flow** (`run_flow`): by id or endpoint name, with `input_value`, a `session_id` to keep a conversation, and
  `tweaks`. A chat flow's reply is at `outputs[0].outputs[0].results.message.text`.
- **List flows** (`list_flows`), **Get a flow** (`get_flow`): a component's id, for tweaks, is under `data.nodes`.
- **Upload a file** (`upload_file`): a run's file; pass the `path` it gives to a Read File component in `tweaks`.
- **List files** (`list_files`, what Check asks), **Delete a file** (`delete_file`).
- **Langflow's version** (`version`), **Is Langflow up** (`health_check`).

## Not done

- Streaming a run's tokens, global variables passed in `X-LANGFLOW-GLOBAL-VAR-*` headers, the webhook address of a
  flow (an HTTP step posts to it), the OpenAI-shaped Responses address.
- Creating, changing, importing and exporting flows; projects; the older `/api/v1/files` addresses of one flow;
  downloading and renaming a file; logs, monitoring and users.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges only (added 2026-12-19): `tests/`, the documentation's sample requests and answers where it gives
them (a run, an uploaded file, the files, a deletion, the version, the health check, one flow), a list of flows with
the fields its sample flow has, and a refusal (404, `Flow not found`, the words of its code).

```sh
openduct app check apps/langflow --bar 80
openduct app test apps/langflow
```
