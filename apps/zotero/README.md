# Zotero

References in a [Zotero](https://www.zotero.org) library: its items listed and searched, one item and what is
attached to it, its collections and tags, and a new reference added.

## Source

Written by hand from the Zotero Web API v3 documentation, read on 2026-12-19: Basics
(<https://www.zotero.org/support/dev/web_api/v3/basics>) and Write Requests
(<https://www.zotero.org/support/dev/web_api/v3/write_requests>). Labels and descriptions are our own words.

## Signing in

Make an API key in your Zotero account settings (<https://www.zotero.org/settings/keys/new>; with write access, to
add references). Your user ID - a number, not your user name - is on the API Keys page
(<https://www.zotero.org/settings/keys>). The key is sent in the `Zotero-API-Key`
header, with `Zotero-API-Version: 3`; the user ID is in every address (`/users/<id>/...`).

## Actions

Each item is Zotero's record: `key`, `version`, and its fields in `data` (`data.title`, `data.creators`,
`data.itemType`, `data.dateAdded`, ...).

- **List items in the library** (`list_items`): by words, type, tag, or changed `since` a library version.
  Attached notes and files are items too: `item_type: -attachment` leaves the files out.
- **Search items** (`search_items`): `qmode` `titleCreatorYear` (when empty) or `everything`.
- **Look up an item** (`get_item`), **List what is attached to an item** (`list_item_children`).
- **List collections** (`list_collections`, what Check asks), **List a collection's items**
  (`get_collection_items`), **List tags** (`list_tags`).
- **Add a reference** (`create_item`): one item; Zotero answers with `successful`, `unchanged` and `failed`, and
  the step fails with Zotero's words when the item is under `failed`.

Lists follow the `Link` header's next page, 100 records each and 10 pages at most. A list given a `limit` or a
`start` reads that one page.

## Limits

- A personal library only (`/users/<id>`); group libraries are not done.
- `create_item` sends the fields named in its inputs; other fields of a type (volume, pages, publisher, ...),
  changing and deleting items (which need the item's version), file uploads and saved searches are not done.
- Each added item carries a new `Zotero-Write-Token`, so a step tried again adds the item again.
- The documentation names a refusal's status and not its body: a refused step says the status and any text sent.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (items over two pages by the `Link` header), an item answered under
`failed`, and a refusal (403), with a made-up library. The item, collection and tag records are shaped from the
documentation's description of them (its own examples are kept outside its pages and were not read), and the
refusals' words are examples.

```sh
openduct app check apps/zotero --bar 80
openduct app test apps/zotero
```
