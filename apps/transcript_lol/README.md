# Transcript LOL

Transcribe audio and video with [Transcript LOL](https://transcript.lol): a recording brought in from a web address,
its transcript read as paragraphs, text or subtitles, searched, translated, and turned into AI insights.

## Signing in

- **An API key** (`transcript_lol`): in your dashboard's **Integrations** page,
  <https://transcript.lol/dashboard/account/integrations>. It is sent as the `x-api-key` header.

## How a recording is transcribed

1. **Transcribe a recording from a web address** (`transcribe_url`) brings the file in to a workspace (its id from
   **List workspaces**); the answer is the recording.
2. A workflow waits (a `wait` step), then **Get a recording** (`get_recording`) until its transcript's status is
   `TRANSCRIPTION_COMPLETE` - or starts from the **A transcript is ready** trigger.
3. **Get a transcript** (`get_transcript`) gives it as paragraphs, words or segments; **Get a transcript as text or
   subtitles** (`get_transcript_text`) as plain text, CSV, SRT or VTT.

## Actions

- Recordings: `transcribe_url`, `list_recordings`, `get_recording`, `update_recording`, `delete_recording`.
- Transcripts: `get_transcript`, `get_transcript_text`, **Search transcripts** (`search_transcripts`).
- Translations: `list_translations`, `create_translation`, `get_translation`.
- Insights: `get_insights`, **Make an insight from a recording** (`create_insight`), `list_prompts`,
  `create_prompt`.
- Workspaces, folders, speakers: `list_workspaces`, `get_workspace`, `create_workspace`, `list_folders`,
  `create_folder`, `list_speakers`, `create_speaker`.
- `get_user`.

## Triggers

- **A transcript is ready** (`transcript_ready`): each recording of a workspace whose transcription has finished,
  asked for every five minutes (the newest 500 recordings are looked at).
- **A new recording** (`new_recording`): each recording added to a workspace, asked for every five minutes.

Transcript LOL's own webhooks (`/webhooks`) are not used: its description names no signature on their deliveries.

## Source

Facts (host, paths, fields, sign-in) from Transcript LOL's own API description, <https://transcript.lol/openapi.yaml>
(version 1.3, OpenAPI 3.1, fetched 2026-11-28; no licence stated, so the labels and descriptions here are our own
words), and its pages on authentication and errors (<https://transcript.lol/docs>), read 2026-11-28. Written by hand
after `openduct app from-openapi` showed the operations.

## Not done

- Uploading a media file (an upload started, its parts put to storage as raw bodies, then completed): a recording is
  brought in from a public web address.
- Transcripts and translations as PDF or Word files (a file answer).
- Webhooks (unsigned), changing and deleting workspaces, folders, speakers and prompts.
- **Create a folder** at the top of a workspace leaves `parentFolderId` out; the description asks for it as null,
  which a step cannot send (an empty field is left out of the body).
- The description and the errors page differ on a refusal's shape (`error` as text, or as `{code, message}`); both
  are read. Neither gives a real refusal's wording: the recorded 401 holds the description's own "Authentication
  failed".

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description, with made-up values.

```sh
openduct app check apps/transcript_lol --bar 80
openduct app test apps/transcript_lol
```
