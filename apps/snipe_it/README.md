# Snipe-IT

Assets such as laptops, phones and screens, and the people they are checked out to, in
[Snipe-IT](https://snipeitapp.com) - hosted, or on your own server.

## Source

Written by hand from the Snipe-IT API reference, <https://snipe-it.readme.io/reference> (read 2026-12-04): List
assets (`GET /api/v1/hardware`), Update an asset (`PATCH /api/v1/hardware/{id}`), Check out an asset
(`POST /api/v1/hardware/{id}/checkout`), List users (`GET /api/v1/users`) and Create a user (`POST /api/v1/users`).
The labels and descriptions are our own words.

## Signing in

**An API key** (`snipe_it`): in Snipe-IT, click your name at the top right, **Manage API Keys**, **Create New
Token**, and give it with your Snipe-IT's address (`https://assets.example.com`). It is sent as
`Authorization: Bearer <key>`, with `Accept: application/json`. The key can do what its user's permissions allow.

## Actions

Assets and people are named by their ids (an asset's id is not its tag: List assets gives both).

- **List assets** (`list_assets`): those of a status (`RTD` - ready to deploy -, `Deployed`, `Undeployable`,
  `Archived`, `Requestable`) or with one status label, of a category, model or location, or matching words; each
  with its tag, serial, model, status label and who has it; every page (up to 2,000).
- **Change an asset** (`update_asset`): the fields given - its status label (`status_id`), name, notes, location, or
  a custom field by its DB field name (`_snipeit_...`).
- **Check out an asset** (`checkout_asset`, the default): to a person (or `to_type` location or asset), with the
  status label it then has (a deployable one), the day it is checked out (by default now), the day it is due back
  and a note.
- **Find people** (`find_users`): by email, username or employee number (exact matches), or by words; every page.
- **Add a person** (`create_user`): first name, username and a password (sent as the password and its
  confirmation), with email, employee number, job title, first day, and whether they may sign in.

Snipe-IT answers many refusals with `200` and `"status": "error"`: these fail the step all the same, in Snipe-IT's
words - or, when it names fields, each field with its first problem.

## Triggers

None.

## Not done

- Checking assets in, accessories, licences, consumables, components and kits; asset models, categories, locations
  and status labels themselves; deleting anything.
- Looking an asset up by its tag or serial alone (List assets with `search` finds it).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the reference above, with
made-up data.

```sh
openduct app check apps/snipe_it --bar 80
openduct app test apps/snipe_it
```
