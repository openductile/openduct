# HeyGen

[HeyGen](https://www.heygen.com/) makes videos of an AI avatar speaking a script - a welcome for a new colleague, a
product walkthrough, a message to a customer - in one of HeyGen's avatars or one made of you. A video made from a
script, its progress and download links read, your videos, avatars and voices listed, and a trigger for each video
finished.

## Source

Written by hand from HeyGen's API reference (v3), <https://developers.heygen.com/docs> - the create-video,
get-video, list-videos, list-avatar-looks, list-audio-voices, webhooks, webhook-events and webhook-retries pages with
their OpenAPI - read on 2026-12-04: the `X-Api-Key` header; `POST /v3/videos` (an avatar video); `GET /v3/videos`
and `/v3/videos/{id}`; `GET /v3/avatars/looks`; `GET /v3/models/audio/voices`; pages by `limit` and `token`;
refusals as `{error: {code, message, param}}`; webhook endpoints made with `POST /v3/webhooks/endpoints` and taken
away with `DELETE`, each delivery signed in the `signature` header (hex HMAC-SHA256 of the body) with the event's id
in `x-heygen-event-id`. Labels and descriptions are our own words.

## Signing in

**An API key.** In HeyGen, **Settings → API** (or the API dashboard) makes a key. API use is paid by API credits,
separate from the web app's plan.

## Actions

- **Make a video** (`create_video`): an avatar look speaks a script, in its own voice or one from List voices;
  16:9, 9:16, 1:1, 4:5 or 5:4; 720p, 1080p or 4k; with a subtitle file when asked. It renders in a few minutes.
- **Get a video** (`get_video`): `pending`, `processing`, `completed` or `failed`, and once done its download link
  (it lasts a limited time: save the file soon), thumbnail, subtitles, length and page.
- **List videos** (`list_videos`): the newest first, by title or folder.
- **List avatars** (`list_avatar_looks`): HeyGen's own or your workspace's, with each look's id, picture and
  default voice.
- **List voices** (`list_voices`): your workspace's, or HeyGen's by language, with a sample to listen to.

## Triggers

- **A video finished** (`video_done`): each avatar video done (`avatar_video.success`) or failed
  (`avatar_video.fail`). The run gets `{event_type, event_data}`; `event_data` holds the `video_id`, `url` (the
  download link), `video_page_url`, `video_share_page_url`, `folder_id` and your `callback_id`. Turning the
  workflow on adds a webhook endpoint in HeyGen and keeps its signing secret; turning it off deletes it. The address
  must be reachable from the internet over https.

## Not done

- Videos from a prompt, a picture or a template, translations, voice cloning, avatars made from your own footage,
  folders and uploads.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up videos - a video made with subtitles, one
read once finished, videos over two pages, avatars and voices listed, a refusal in HeyGen's words, the webhook endpoint
added and deleted, a signed delivery that runs and a forged one refused.

```sh
openduct app check apps/heygen --bar 80
openduct app test apps/heygen
```
