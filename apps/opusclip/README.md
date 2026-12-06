# OpusClip

[OpusClip](https://www.opus.pro/) turns a long video - a YouTube upload, a Zoom recording, a podcast, a webinar -
into short clips with captions, reframed for phones. A project started from a video's link, its clips listed with
their titles, hashtags and download links, and a project shared.

## Source

Written by hand from OpusClip's API reference, <https://help.opus.pro/api-reference/overview> - the create-project,
get-clips, share-project, limitation and webhook pages with their OpenAPI - read on 2026-12-04: an API key as a
bearer token (and `x-opus-org-id` for a user in more than one organisation); `POST /api/clip-projects`;
`GET /api/exportable-clips?q=findByProjectId`; `POST /api/clip-projects/{id}/update-visibility`. Labels and
descriptions are our own words.

## Signing in

**An API key.** OpusClip's API comes with its paid plans (Pro, Max, Business): **Settings → API** in OpusClip makes
a key (`sk-...`). The organisation's id (`org_...`) is needed only when you belong to more than one. A project needs
at least 10 credits (about ten minutes of video); the Pro and Max plans include 900 credits of API use a month,
after which OpusClip refuses until the first of the next month. 30 calls a minute at most.

## Actions

- **Clip a video** (`create_project`): a long video's public link (YouTube, Vimeo, Zoom, Google Drive, Dropbox, an
  MP4's address) sent to be clipped - by ClipBasic (talking videos, guided by topics) or ClipAnything (any video,
  guided by a prompt), clips of 0-30, 30-60, 60-90 or 90-180 seconds, portrait, landscape or square. OpusClip calls
  the address given (or emails) when the clips are ready, or when it failed.
- **List a project's clips** (`list_clips`): each clip's title, description, hashtags, length, and the links to
  watch it and download it. The links last while the project does (30 days by default).
- **Share a project** (`share_project`): open to anyone with its link (`PUBLIC`), or private again (`DEFAULT`).

## Not done

- A trigger for finished projects: OpusClip signs its calls over the body and a salt sent in another header, which
  OpenDuct's triggers cannot check. A workflow gives a waiting step's one-time address as `notify_url` instead.
- Uploading a file, collections, brand templates, censor and thumbnail jobs, transcripts and social posting.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up projects - a video sent to be clipped
with an address to call, its clips listed, a project shared, and the refusal when the month's API allowance is spent.

```sh
openduct app check apps/opusclip --bar 80
openduct app test apps/opusclip
```
