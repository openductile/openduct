# CompanyCam

Job site photos in [CompanyCam](https://companycam.com/): projects found, read, created and updated, their photos
listed, comments added, and new photos and projects as they come.

## Source

Written by hand from CompanyCam's developer portal, read on 2026-12-04: <https://developers.companycam.com/> and its
OpenAPI <https://developers.companycam.com/openapi/public_api_v1.yaml> - the Public API at
`https://api.companycam.com/public_api/v1` (the `/v2` API is legacy, supported until September 2027), projects,
project search, photos, comments and webhooks, answers as `{data, errors, meta}` with a cursor in
`meta.next_cursor`; the OAuth 2.0 page (granular `{resource}:{action}` scopes); the access token page; and the webhooks
page (deliveries as `{event_type, created_at, payload, webhook_id}`, signed in `X-CompanyCam-Signature` with a base64
HMAC-SHA1 of the body and the webhook's token). Labels and descriptions are our own words.

## Signing in

- **A personal access token**: in CompanyCam, **Integrations** → **Access Tokens**
  (<https://app.companycam.com/access-keys>); choose *Read & Write* for the actions that change things and for the
  trigger. It acts as you.
- **Sign in with CompanyCam** (OAuth 2.0): in CompanyCam, **Integrations** → **Applications** → register an
  application with the callback address shown under **Settings → App sign-ins**, and give its client id and secret to
  this install. It asks for `projects:read`, `projects:write`, `photos:read`, `comments:write`, `webhooks:read`,
  `webhooks:write` and `webhooks:destroy`.

## Actions

- **Find projects** (`find_projects`): by words in the name or address, or all of them; by status, labels or
  customer.
- **Get a project** (`get_project`), **Create a project** (`create_project`; a primary contact needs a name, an email
  and a phone) and **Update a project** (`update_project`).
- **List a project's photos** (`list_photos`): between two days if given; each with when and by whom it was taken,
  where, its description, and `original_url` and `web_url` for the full-size and web-size image. An HTTP step
  downloads one as a file (`response: file`).
- **Get a photo** (`get_photo`): the same for one photo.
- **Comment on a project** (`add_comment`).

## Triggers

- **A new photo or project** (`new_event`): turning the workflow on registers its address with CompanyCam for the
  events named (`photo.created` when none are: a photo taken and processed; others include `project.created`,
  `photo.updated`, `photo.tag_added` and `comment.created`), with a token of its own; each delivery is checked against
  `X-CompanyCam-Signature` and runs with `event_type`, `created_at` and `record` (the photo, project or comment as
  CompanyCam sends it). Turning it off removes the webhook. Read the photo back with **Get a photo** for its links.

## Not done

- Documents, checklists, tasks, labels and tags, customers, users, groups, price book items, proposals and invoices,
  uploading photos, and the legacy `/v2` API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up projects and photos - projects found by
address over two pages, one read, created and renamed, a day's photos and one photo read, a comment, a refusal in
CompanyCam's words, and the trigger registered, a signed photo delivery and one with a wrong signature.

```sh
openduct app check apps/companycam --bar 80
openduct app test apps/companycam
```
