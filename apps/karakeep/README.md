# Karakeep

Your [Karakeep](https://karakeep.app) bookmarks: a link saved with its title, note and tags (a tag made when it is
new), put on a list, found by an address or a search, and the newest listed with their tags, summary and the page's
own title.

## Source

Written by hand from Karakeep's OpenAPI description, `packages/open-api/karakeep-openapi-spec.json` in
`github.com/karakeep-app/karakeep` (read on 2026-12-04; published at <https://docs.karakeep.app/api>). Labels and
descriptions are our own words.

## Signing in

Your Karakeep's address with `/api/v1` (`https://karakeep.example.com/api/v1`) and an API key from **User Settings →
API Keys**.

## Actions

- **Save a link** (`save_link`): an address, with a `title` and `note` if given; Karakeep reads the page afterwards
  (its title, description and tags by AI if turned on). An address saved already gives its bookmark, with
  `saved_before` true.
- **Tag a bookmark** (`add_tags`): tags by name; one not there yet is made.
- **Put a bookmark on a list** (`add_to_list`): on a list made by hand.
- **Find a bookmark by its address** (`find_by_url`): its id, or null.
- **List bookmarks** (`list_bookmarks`): newest first, archived or favourites only if asked, up to 10 pages.
- **Search bookmarks** (`search`): by words, or by meaning (`semantic`, `hybrid`).
- **List the lists** (`list_lists`).

## Not done

Text and file bookmarks, changing or removing bookmarks, tags and lists themselves, highlights, assets, feeds,
backups, the admin's tasks, and the readable text of a page.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a link saved, a revoked key
(refused), two tags put on, a bookmark put on a list, an address found, the newest bookmark, a search, and the lists.

```sh
openduct app check apps/karakeep --bar 80
openduct app test apps/karakeep
```
