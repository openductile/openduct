# Fathom

The meetings [Fathom](https://fathom.video) records and writes up - each with its summary, action items, transcript and
the CRM contacts, companies and deals it matched - its teams and their members, and a run for each new meeting.

## Source

Written by hand from the Fathom External API's description, <https://developers.fathom.ai/api-reference/openapi.yaml>
(version 1.0.0), with <https://developers.fathom.ai/api-overview.md> (rate limits) and
<https://developers.fathom.ai/webhooks.md>, read on 2026-12-04: the `X-Api-Key` header; `GET /meetings` and its
filters and `include_*` switches; `GET /recordings/{id}/summary` and `/transcript`; `GET /teams` and `/team_members`;
cursor pages (`next_cursor`). Labels and descriptions are our own words.

## Signing in

**An API key**: in Fathom, **Settings** → **API Access** → **Generate API key**. It reads the meetings you recorded
and those shared with you (on a Team plan, your teams'). It is sent in the `X-Api-Key` header. Fathom allows 60 calls a
minute, and 30 for those with summaries or transcripts.

## Actions

- **Find meetings** (`list_meetings`): by when they were made, who recorded them (an email), their team, their meeting
  type and whether outsiders were invited (`only_internal`, `one_or_more_external`), with `action_items` (each with
  its `description`, `assignee` {`name`, `email`} and a link to the moment), `default_summary`
  (`markdown_formatted`), `transcript` and `crm_matches` when asked. Every page, up to 500.
- **Get a meeting's summary** (`get_summary`) and **Get a meeting's transcript** (`get_transcript`): by the recording's
  id; each transcript line has its `speaker` (`display_name`, `matched_calendar_invitee_email`), `text` and
  `timestamp`.
- **List teams** (`list_teams`) and **List team members** (`list_team_members`, all or one team's).

## Triggers

- **A new meeting** (`new_meeting`): each meeting made since the poll before - asked every five minutes, with an hour
  to spare for Fathom's processing, and each run once - with its action items and summary, and its transcript and CRM
  matches when `with` names them. It can be kept to meetings with outsiders, or to one team. The first poll only notes
  what is there.

## Not done

- Fathom's webhooks: they are signed the way that puts the message's id header in what is signed, which an app
  trigger here does not check; the trigger asks instead.
- Recording downloads, meeting types and users' permissions.
- Signing in with OAuth: Fathom reviews each OAuth app, and its summaries come only through `/recordings` there.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a week's meetings with outsiders
over two pages, a summary, a transcript, the teams, a team's members, a key no longer valid, and a poll that passes a
meeting seen before.

```sh
openduct app check apps/fathom --bar 80
openduct app test apps/fathom
```
