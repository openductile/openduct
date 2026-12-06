# Google Meet

The meetings held in Google Meet - when they started and ended, who took part - with their recordings (MP4 files Meet
saves in Google Drive) and transcripts (Google Docs), read only - such as each recording filed in the right Drive
folder after the meeting, or a meeting's transcript handed on.

It asks Google for one permission only, `meetings.space.readonly`: it can read meetings and their records, and change
nothing.

## Source

Written from Google's own description of the Meet REST API (its discovery document,
<https://meet.googleapis.com/$discovery/rest?version=v2>, revision 20261201), read on 2026-12-04:
`conferenceRecords.list` and `.get`, `recordings.list`, `transcripts.list`, `participants.list` and `spaces.get`, the
scope each takes, and Google's `{error: {code, message}}` refusals. Labels and descriptions are our own words.

## Registering this installation with Google (once, by its admin)

1. In the [Google Cloud console](https://console.cloud.google.com), enable the **Google Meet REST API** for a project.
2. Under **APIs & Services → Credentials**, create an **OAuth client ID** (a web application) with the redirect URI
   shown in OpenDuct under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`).
3. On the consent screen, add the scope `https://www.googleapis.com/auth/meetings.space.readonly`.
4. Copy the client ID and secret into **Settings → App sign-ins → Google Meet**.

## Connecting an account

Under Credentials, add a Google Meet credential and **Connect** as the person whose meetings are read: Meet shows the
meetings held in spaces they own or organised.

## Actions

- **List meetings held** (`list_conferences`, the default): newest first; those that ended after a time, those in one
  meeting code, or as Meet's own filter says (`space.meeting_code`, `space.name`, `start_time`, `end_time`); up to
  1,000. Meet keeps a meeting's record for 30 days after it ends.
- **Get a meeting held** (`get_conference`), by its name (`conferenceRecords/...`) or id.
- **List a meeting's recordings** (`list_recordings`): each `FILE_GENERATED` once its MP4 file is in Google Drive, with
  `driveDestination.file` (the Drive file's id, to move or download with the Google Drive app) and a link to play it.
- **List a meeting's transcripts** (`list_transcripts`): with the Google Docs document, once ready.
- **List who took part** (`list_participants`): signed-in people by name, anonymous guests, and phone callers.
- **Get a meeting space** (`get_space`): by its name or meeting code - its link and the meeting going on in it now.

## Triggers

None: Meet tells of new recordings only through Google Workspace events on Google Cloud Pub/Sub, which an app here
cannot receive; **List meetings held** with `ended_after` on a schedule gives the same news.

## Not done

- Making and changing meeting spaces, ending meetings, and members (they need wider scopes), transcript entries one
  by one, and smart notes.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - meetings listed over two pages and
by meeting code, a meeting read, its recordings, transcripts and participants, a space read by meeting code, and a
refusal in Google's words.

```sh
openduct app check apps/google_meet --bar 80
openduct app test apps/google_meet
```
