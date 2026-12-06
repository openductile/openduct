# ArchiveBox

Your own [ArchiveBox](https://archivebox.io/) web archive: pages saved whole - as HTML, a PDF, a screenshot, the
text and more, as your ArchiveBox is set up - with tags, and the saved copies found and read, each with where its
copy is, so a link that later breaks still opens.

## Source

Written by hand from ArchiveBox's REST API (v1), as its source defines it and every install shows it at
`/api/v1/docs`: `archivebox/api/v1_api.py`, `v1_cli.py`, `v1_core.py` and `auth.py` in
github.com/ArchiveBox/ArchiveBox at v0.9.77, read on 2026-12-04 - the `X-ArchiveBox-API-Key` header;
`POST /api/v1/cli/add` (`urls`, `tag`, `depth`, `update`) answered with the crawl's id and the new snapshots' ids;
`GET /api/v1/core/snapshots` (filters `url`, `tag`, `title`, `search`, `created_at__gte`; `limit` and `offset`)
and `GET /api/v1/core/snapshot/{id}`; refusals as `{detail}` or `{succeeded: false, message}`. ArchiveBox marks its
REST API as alpha: a later version may change it. Labels and descriptions are our own words.

## Signing in

**An API token.** In your ArchiveBox's admin (`/admin`), **API Tokens → Add**, for the user the pages are saved as.
The address is your ArchiveBox's with `/api/v1`, such as `https://archive.example.com/api/v1`. One on your own
network needs OpenDuct started with `--allow-private-network`.

## Actions

- **Save pages** (`save_pages`): addresses saved whole, in the background, with tags (and links one step further,
  with `depth: 1`); gives the new saved pages' ids.
- **Find saved pages** (`find_snapshots`): by address, tag, title, words in them or when they were saved (up to 500).
- **Get a saved page** (`get_snapshot`): its address, title, status (`queued`, `started`, `sealed` when done) and
  `archive_path` - the copy is at your ArchiveBox's web address followed by `/` and that path.

## Not done

- Removing, re-saving and tagging saved pages, crawls, and ArchiveBox's own webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up pages - a page saved with tags, one read
back by its id, pages found by a tag over two pages, and a refusal in ArchiveBox's words.

```sh
openduct app check apps/archivebox --bar 80
openduct app test apps/archivebox
```
