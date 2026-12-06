# Pexels

Free photos and videos from [Pexels](https://www.pexels.com): searched by words, orientation, size and colour, or the
curated ones, each with its sizes and the credit to give.

## Source

Written by hand from the [Pexels API documentation](https://www.pexels.com/api/documentation/), read on 2026-12-04.
Labels and descriptions are our own words.

## Signing in

**An API key** (`pexels`): sign up at <https://www.pexels.com/api/> and copy **Your API key**. Pexels allows 200
requests an hour and 20,000 a month by default (more on request, free). Its terms ask that a page using the photos
links to Pexels ("Photos provided by Pexels") and, where possible, credits each photographer: every photo here comes
with a `credit` ("Photo by Ana Sample on Pexels") and its `url` to link it to. Pexels' terms also forbid using the API
to copy what Pexels itself is (a wallpaper app of its photos, say).

## Actions

- **Search photos** (`search_photos`, the default): for some words, `landscape`, `portrait` or `square`, of at least a
  size (`large` 24 MP, `medium` 12 MP, `small` 4 MP), a colour, the words' language; up to 80 a page.
- **Curated photos** (`curated_photos`): the ones Pexels' team picks.
- **Get a photo** (`get_photo`): by its id.
- **Search videos** (`search_videos`): with each one's length, a still, its maker and its `files` (quality, size, link).

Each photo has its `width`, `height`, `alt` (what it shows), `avg_color`, `photographer` and their page, `src` (the
picture's address at each size: `original`, `large2x`, `large` 940x650, `medium`, `small`, `portrait` 800x1200,
`landscape` 1200x627, `tiny`), `url` (its page on Pexels) and `credit`.

## Triggers

None: a workflow on a schedule reads what it needs (see the actions above).

## Not done

- Collections, popular videos, and one video by its id (the documentation's address for it is unclear).
- Refusals: Pexels documents no refusal body, so a refusal says only its status (429 when the hour's requests are used).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a photo search, curated photos, a
photo by id, a video search, and a refused key.

```sh
openduct app check apps/pexels --bar 80
openduct app test apps/pexels
```
