# Supadata

[Supadata](https://supadata.ai) turns videos and web pages into text: what is said in a video on YouTube, TikTok,
Instagram, X or Facebook (or in a media file) as a transcript, a video's details, a YouTube playlist's videos, and a
web page as Markdown - such as a whole course playlist's lessons kept as documents to search and quote.

## Source

Written by hand from Supadata's own OpenAPI description (version 1.3.0, linked from <https://docs.supadata.ai>) and
its pages Transcript, Metadata, Playlist, Playlist Videos and Scrape, read on 2026-12-04. Labels and descriptions are
our own words. Supadata's older `/youtube/video` and `/youtube/transcript`, marked deprecated, are left out.

## Signing in

**An API key**, from the Supadata dashboard (<https://dash.supadata.ai>). Each request uses credits of your plan: a
transcript from captions a video has costs less than one written by AI.

## Actions

- **Get a video's transcript** (`get_transcript`, the default): by the video's address, as one text or (with
  `with_times`) in timed parts, in the language asked for when there is one. `mode`: `native` uses only the captions
  the video has; `auto` (Supadata's default) writes one with AI when there are none; `generate` always does. When the
  work is long, Supadata answers with a `jobId` instead. A video with no transcript to be had is refused with
  "Transcript Unavailable".
- **Get a transcript asked for earlier** (`get_transcript_job`): by its `jobId` - `queued`, `active`, `completed`
  (with the text) or `failed`.
- **Get a video's details** (`get_metadata`): title, author, views, likes, comments, tags and when it was posted.
- **Get a YouTube playlist** (`get_playlist`), **List a YouTube playlist's videos** (`playlist_videos`: the video ids
  in the playlist's order, up to 5,000).
- **Read a web page** (`scrape_page`): as Markdown, with the addresses it links to.

## Triggers

None: Supadata answers what it is asked.

## Not done

- Batches, YouTube search, channels, translation of transcripts, site maps and crawls, and AI extraction (`/extract`).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a transcript from captions, one
given as a jobId and read later, a video's and a playlist's details, a playlist's videos, a web page, and a refusal in
Supadata's words.

```sh
openduct app check apps/supadata --bar 80
openduct app test apps/supadata
```
