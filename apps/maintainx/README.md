# MaintainX

Work orders in [MaintainX](https://www.getmaintainx.com/), the maintenance and asset app: opened (once per outside
id, such as an alert's), read, commented on and moved along.

## Source

Written by hand from MaintainX's REST API v1 description, <https://api.getmaintainx.com/v1/openapi.json> (shown at
<https://api.getmaintainx.com/v1/docs>), read on 2026-12-04: bearer API keys and the `x-organization-id` header for a
key of several organisations; `POST /workorders`, `PATCH /workorders/external/{externalId}` (create or update by an
outside id), `GET /workorders/{id}`, `POST /workorders/{id}/comments`, `PATCH /workorders/{id}/status`, and the
`{errors: [{error}]}` and `{error}` refusals. Labels and descriptions are our own words.

## Signing in

**An API key**: in MaintainX, **Settings** → **Integrations** → **API Keys** → generate one. It acts as the user who
made it. Give the organisation's id too only when the key works for several organisations.

## Actions

- **Open a work order** (`create_work_order`): title, what to do, priority (`NONE`, `LOW`, `MEDIUM`, `HIGH`), asset,
  location, categories, the team it goes to, when it is due and its type.
- **Open or update a work order by an outside id** (`upsert_work_order`): the same, kept under an id from another
  system; a second call with that id updates the same work order instead of opening another.
- **Get a work order** (`get_work_order`): title, status, priority, asset and dates.
- **Comment on a work order** (`add_comment`).
- **Move a work order along** (`set_status`): `OPEN`, `IN_PROGRESS`, `ON_HOLD`, `DONE` or `CANCELED`.

## Not done

- Assets, parts, meters, procedures, attachments and MaintainX's own webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a work order opened under an
alert's id, one for a team with a due date, one read, a comment, one marked done, and a refusal in MaintainX's words.

```sh
openduct app check apps/maintainx --bar 80
openduct app test apps/maintainx
```
