# Fireflies.ai

Meeting notes from [Fireflies.ai](https://fireflies.ai): transcripts and summaries found and read, questions asked
about them, meetings shared, and the notetaker sent to a meeting or handed a recording.

## Signing in

- **An API key** (`fireflies`): at <https://app.fireflies.ai>, **Integrations → Fireflies API**. It is sent as
  `Authorization: Bearer <key>`. For the trigger, the credential also holds the webhook's **Signing Secret**.

## Actions

- Meetings: **List meetings** (`list_transcripts`), **Get a meeting** (`get_transcript`: people, links, summary,
  action items), **Get what was said in a meeting** (`get_transcript_text`), **Rename a meeting** (`update_title`),
  **Change who can see a meeting** (`update_privacy`), **Share a meeting by email** (`share_meeting`), **Delete a
  meeting** (`delete_transcript`).
- The notetaker: **Send the notetaker to a meeting** (`add_to_live_meeting`), **List meetings going on now**
  (`list_active_meetings`), **Transcribe a recording from a web address** (`upload_audio`).
- AskFred: **Ask about your meetings** (`ask_fred`), **Ask a follow-up question** (`ask_fred_again`),
  `list_askfred_threads`, `get_askfred_thread`.
- Clips: **Cut a clip from a meeting** (`create_bite`), `list_bites`.
- People and places: `get_user`, `list_users`, `list_channels`, `list_contacts`.

Some of these need a paid Fireflies plan or an admin (uploads, a teammate's live meetings); Fireflies says so in
its refusal.

## Triggers

- **A meeting was transcribed or summarized** (`meeting_event`): each event the Webhooks V2 webhook sends for a
  meeting you own (`meeting.transcribed`, `meeting.summarized`, `meeting.bot_joined`), checked against its
  `X-Hub-Signature` header (`sha256=` and the HMAC-SHA256 of the body, in hex, with the Signing Secret). The webhook
  is made in Fireflies' own page, <https://app.fireflies.ai/integrations/api/webhook>: give the workflow's address,
  enter a Signing Secret of your own (and copy it into the credential), pick the events, save. The run gets the
  event and the meeting's id; a **Get a meeting** step reads the rest. A webhook with no Signing Secret is not taken.

## Source

Facts (host, queries, arguments, fields, sign-in, errors, the webhook and its signature) from Fireflies.ai's own API
reference, <https://docs.fireflies.ai> (the pages listed in <https://docs.fireflies.ai/llms.txt>: authorization,
errors and error codes, each query and mutation used, Webhooks V2), read 2026-11-28. No licence is stated, so the
labels and descriptions here are our own words. Written by hand: the API is GraphQL and has no OpenAPI description.

## Not done

- Analytics, AI Apps, user groups and roles, live action items and soundbites, pausing a recording, moving a meeting
  to a channel, a password-protected share link, rule executions, audit events, the realtime (socket) API.
- The legacy Webhooks V1.
- Uploading a file itself: Fireflies takes a recording by its web address only.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the reference's queries and examples, with made-up values; the two refusals are
Fireflies' documented errors (`object_not_found`, `paid_required`); the webhook deliveries are signed as Fireflies
documents it, with a tool of our own.

```sh
openduct app check apps/fireflies --bar 80
openduct app test apps/fireflies
```
