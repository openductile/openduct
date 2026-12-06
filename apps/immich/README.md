# Immich

Your own [Immich](https://immich.app) photo library: photos and videos found by when they were taken or uploaded, one
read or its original downloaded, the day's "on this day" memories, and a run for each new upload.

## Source

Written by hand from Immich's OpenAPI description (`open-api/immich-openapi-specs.json` in
github.com/immich-app/immich, v3.4.0-rc.0, read 2026-12-04) and its API docs (<https://api.immich.app>). Labels and
descriptions are our own words.

## Signing in

**Your Immich's address and an API key**: in Immich, **Account Settings** → **API Keys** → **New API Key**. The
permissions `asset.read`, `asset.download` and `memory.read` are enough. Sent as the `x-api-key` header.

## Actions

- **Find photos and videos** (`search_assets`): uploaded after a time (`uploaded_after`), taken after or before a
  time, only `IMAGE` or `VIDEO`, only favourites; newest first, with EXIF (camera, place, date taken), every page up
  to 5,000. It uses Immich's flat filters and page numbers, which work from v2 on; Immich marks them deprecated from
  v3.2 in favour of `filter` and `cursor`, and still takes them in v3.4.
- **Get a photo or video** (`get_asset`): by id, with EXIF, people and tags.
- **Download the original** (`download_original`): the file as it was uploaded, kept by the run as a file for the
  steps after (to copy it to storage, send it in a message).
- **On this day** (`list_memories`): the memories Immich made for a day (`for`, today when empty), each with
  `data.year` and its photos.

## Triggers

- **A new photo or video** (`new_asset`): Immich sends no webhooks, so it is asked every 15 minutes (unless the
  workflow says) for what was uploaded in the last two days; each photo or video not seen before starts a run. The
  first poll notes what is there and runs nothing.

## Not done

- Uploading, albums, people, tags, sharing links, and the newer `filter` search.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - photos over two pages, one read,
one original downloaded, a day's memories, a key without the download permission, and a poll that finds one new upload.

```sh
openduct app check apps/immich --bar 80
openduct app test apps/immich
```
