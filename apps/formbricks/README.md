# Formbricks

[Formbricks](https://formbricks.com), the open-source survey and form platform, on Formbricks Cloud or your own
server: surveys listed and read, their responses listed and read, and a run for each response created, changed or
finished.

## Source

Written by hand from Formbricks' API documentation, <https://formbricks.com/docs/api-reference/rest-api>, read on
2026-12-04: API keys, the v1 Management API (surveys and responses; Formbricks calls v1 its stable API), the v2
webhook endpoints, and the webhooks page (events and what a delivery holds). The refusal shape is from Formbricks'
code (`apps/web/app/lib/api/response.ts`). Labels and descriptions are our own words.

## Signing in

- **API key**: in Formbricks, **Organization settings** → **API Keys** → **Add API Key**, adding each workspace it
  should reach under *Workspace Access* (read for the actions; write for the trigger, which adds a webhook). It is
  sent in the `x-api-key` header.
- **Your own Formbricks** (optional): its address, such as `https://forms.example.com`; app.formbricks.com when empty.

## Actions

- **List surveys** (`list_surveys`): each survey's `id`, `name`, `type` (`link` or `app`), `status` and `questions`.
- **Get a survey** (`get_survey`): with its questions (id, type, headline, choices), to read a response's answers.
- **List a survey's responses** (`list_responses`): each with `data` (the answers by question id), `finished`,
  `meta` and `tags`; up to 1,000.
- **Get a response** (`get_response`).

## Triggers

- **A survey response** (`response`): each response to the workspace's surveys (or the surveys named), by default
  once finished (`responseFinished`; `responseCreated` and `responseUpdated` when named). A run gets `event` and
  `data`: the response, with its answers by question id (`data.data`) and by question code
  (`data.dataByQuestionCode`, such as `visit_reason`), `finished`, `meta` and `survey.title`. Turning the workflow
  on adds a webhook to the workspace (it needs the workspace's id), and turning it off removes it.
  Formbricks signs its deliveries the Standard Webhooks way, which is not checked here; instead the webhook's
  address carries a token of the workflow's own (`?token=`), and a delivery without it runs nothing.

## Not done

- Creating and changing surveys and responses, contacts, action classes and single-use links.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with a made-up survey - the surveys, one survey on a
Formbricks of one's own, its responses, one response, a survey not found, a finished response with the token, one
without, and the webhook added and removed.

```sh
openduct app check apps/formbricks --bar 80
openduct app test apps/formbricks
```
