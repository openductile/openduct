# Cockpit

Content of your own [Cockpit](https://getcockpit.com): a model's items listed with a filter and an order, read,
saved and removed; singletons and trees read; items aggregated; assets looked up; and a workflow started for each new
item.

Written by hand from Cockpit's own API pages (<https://getcockpit.com/documentation/core/api/content>, `/assets` and
`/authentication`) and the API descriptions its code carries for its own API playground
(`github.com/Cockpit-HQ/Cockpit` at `47254975a029`: `modules/Content/api.php`, `modules/Assets/api.php`; MIT licence).
Read 2026-11-28.

## Signing in

- **An API key** (a Cockpit credential): the Cockpit's API address (`https://cockpit.example.com/api`), and an API key - in Cockpit, your user's profile → **API Key**, or a
  key of its own with a role under the API settings. It is sent in the `api-key` header, and may do what its role
  may.

Every Cockpit shows its whole API, with its own models, at `/system/api`.

## Actions

- **List a model's items** (`list_items`): the published items of a collection, every page; a filter in Mongo's
  query form, an order, only some fields, a language, linked items filled in.
- **Look up an item** (`get_item`), **Find one item, or read a singleton** (`find_item`).
- **Add or change an item** (`save_item`, the default): a new one, or - with its `_id` among the fields - that one
  changed. **Delete an item** (`delete_item`).
- **Read a tree** (`get_tree`), **List items of several models** (`list_items_of_models`), **Aggregate a model's
  items** (`aggregate_items`), **Look up an asset** (`get_asset`).

Filters, orders and field lists are JSON text, as Cockpit's API takes them: `{"category": "news"}`,
`{"_created": -1}`, `{"title": 1}`.

## Triggers

- **A new item** (`new_item`), asked every 5 minutes: each item published in a collection, the newest first.

## Not done

- Uploading assets and the image API (thumbnails come as a file or an address), GraphQL, and the add-ons' own calls
  (pages, menus, forms): each Cockpit lists what it has at `/system/api`.
- Webhooks: Cockpit's API pages describe none.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Cockpit's pages and descriptions (`tests/`): what each request sends, answers of the
described shapes (two pages with a total), refusals in Cockpit's own words (a model that is not there, a role that may
not write), and the poll.

```sh
openduct app check apps/cockpit --bar 80
openduct app test apps/cockpit
```
