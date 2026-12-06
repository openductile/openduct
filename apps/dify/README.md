# Dify

Apps built in [Dify](https://dify.ai), on Dify Cloud or your own server: a workflow app run with its inputs, waited
for, and its outputs.

## Source

Written by hand from the Service API description Dify publishes, read on 2026-12-04
(`en/api-reference/openapi_service.json` of <https://github.com/langgenius/dify-docs>, shown at
<https://docs.dify.ai/en/api-reference>): the base address `https://api.dify.ai/v1` (or your own), the app's API key
sent as `Authorization: Bearer`, `POST /workflows/run` with `inputs`, `user` and `response_mode: blocking`, its
answer (`data` with `outputs`, `status`, `error`, `elapsed_time`, `total_tokens`) and the `{code, message, status}`
refusals. Labels and descriptions are our own words.

## Signing in

**An app's API key**: in Dify, open the workflow app → **API Access** → **API Key**. Each key belongs to one app, so
a credential runs that app. For your own Dify, give its API address (`https://dify.example.com/v1`); Dify Cloud
otherwise.

## Actions

- **Run a workflow app** (`run_workflow`): its input variables by name (at least one), and who it runs for (`user`,
  an id of your choice); waits for the run and gives its `outputs` as the app's End node names them, its `status`
  (`succeeded`, `failed` ...) and `error`.

## Not done

- Chat apps and chatflows (a message and a conversation): their `inputs` must be sent even when empty, which this
  app's requests cannot do yet. Streaming, files, knowledge bases.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a workflow run with the
documentation's blocking answer, and a refusal in Dify's words.

```sh
openduct app check apps/dify --bar 80
openduct app test apps/dify
```
