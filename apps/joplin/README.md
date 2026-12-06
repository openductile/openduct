# Joplin

Your [Joplin](https://joplinapp.org/) notes, through the desktop app's own Data API (the Web Clipper service): found
by a search, listed - one notebook's or all, the last changed first - read, written and changed.

## Source

Written by hand from the Joplin Data API reference, <https://joplinapp.org/help/api/references/rest_api> (its source
is `readme/api/references/rest_api.md` in github.com/laurent22/joplin), read on 2026-12-04: a token as the `token`
query parameter on every call; `GET /search` (notes, or notebooks with `type=folder`), `GET /notes` and
`GET /folders/:id/notes`, `GET /notes/:id`, `POST /notes`, `PUT /notes/:id`; `fields`, `order_by`, `order_dir`,
`limit` (at most 100) and `page`; answers as `{items, has_more}`; times in milliseconds; refusals as `{error}`.
Labels and descriptions are our own words.

## Signing in

**The Web Clipper token.** In Joplin's desktop app: **Tools → Options → Web Clipper** - turn the service on, and
copy the token under **Advanced options**. The address is where the service answers: `http://localhost:41184` on the
same machine (the port is shown on that page). The service runs while the desktop app is open, on that machine only,
so OpenDuct must run on the same machine (or reach it on your own network) and be started with
`--allow-private-network`.

## Actions

- **Search notes** (`search_notes`): notes that match a search in Joplin's own syntax (words, `"a phrase"`, `tag:`,
  `notebook:`), with their text in Markdown.
- **Find notebooks** (`find_notebooks`): notebooks by name, `*` for any characters - with their ids.
- **List notes** (`list_notes`): a notebook's notes, or every note, the last changed first (up to 200).
- **Get a note** (`get_note`): title, text, notebook, where it came from, to-do state and times.
- **Write a note** (`create_note`): title and Markdown text in a notebook, or a to-do with a due time.
- **Change a note** (`update_note`): title, text, notebook or the time a to-do was done.

## Triggers

- **A note written or changed** (`changed_note`): each note written or changed, in one notebook or any, asked for
  every 5 minutes (the last 200 changed are looked at).

## Not done

- Tags, attachments (resources), revisions and the events feed; Joplin Server and Joplin Cloud, which have no
  documented API of their own.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up notes - a search, notebooks found, a
notebook's notes over two pages, a note read, a to-do written, a note changed, a changed note picked up by the trigger,
and a wrong token refused in Joplin's words.

```sh
openduct app check apps/joplin --bar 80
openduct app test apps/joplin
```
