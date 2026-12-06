# Directus

[Directus](https://directus.io), the headless CMS and data platform, on your own server or Directus Cloud: items of
any collection read and changed by their id.

## Source

Written by hand from Directus's documentation, read on 2026-12-04: authentication (a user's static token sent as
`Authorization: Bearer`), Flows (the event hook trigger and its `$trigger` - `event`, `payload`, `key` or `keys`,
`collection` - and the Webhook / Request URL operation) at <https://directus.io/docs>, and the API description
Directus publishes (`packages/specs` of <https://github.com/directus/directus>: `/items/{collection}/{id}`, the
`fields` parameter, answers as `{data}` and refusals as `{errors: [{message}]}`). Labels and descriptions are our own
words.

## Signing in

Give your Directus's address (`https://cms.example.com`) and **a static token**: in the User Directory, open the user
the workflow acts as (one whose role may read - and, to change items, update - the collections it touches), generate
a **Token**, and save the user. It is sent as `Authorization: Bearer ...`.

## Actions

- **Get an item** (`get_item`): one item of a collection by its id, with all its own fields or only those named
  (`title,slug,author.name`).
- **Change an item** (`update_item`): some of its fields; the others are left as they are.

## Starting a workflow from Directus

Directus calls a workflow from a Flow: **Settings → Flows → Create Flow**, the **Event Hook** trigger (type *Action
(Non-Blocking)*, scope `items.create` and `items.update`, the collections), and a **Webhook / Request URL** operation:
method POST, this workflow's address as the URL, a header `Authorization: Bearer <the workflow's token>`, and the
request body `{{ $trigger }}` - the event, the fields that changed (`payload`), the item's id (`key`, or `keys` for a
change) and its collection.

## Not done

- Listing items with filters, creating and deleting them; files, users and the schema.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - an article read with chosen
fields, one changed, and a refusal in Directus's words.

```sh
openduct app check apps/directus --bar 80
openduct app test apps/directus
```
