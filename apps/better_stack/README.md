# Better Stack

[Better Stack](https://betterstack.com)'s uptime incidents and monitors: incidents found by state, monitor or cause,
acknowledged and resolved; monitors with their status; and a run for each incident as it starts, is acknowledged and
is resolved.

## Source

Written by hand from Better Stack's Uptime API reference, <https://betterstack.com/docs/uptime/api/> - the pages
List all incidents, Acknowledge an ongoing incident, Resolve an ongoing incident and List all existing monitors -
read on 2026-12-04: the bearer API token and `team_id`; `GET https://incidents.betterstack.com/api/v7/incidents` and
its filters; `POST /api/v7/incidents/{id}/acknowledge` and `/resolve`; `GET /api/v4/monitors`; pages by
`pagination.next` (a whole address); refusals as `{errors}`. Labels and descriptions are our own words.

## Signing in

**An API token**: in Better Stack, **Settings** → **API tokens** → a team-based token for Uptime. It is sent as a
bearer token. A global token that reaches several teams also needs the team's id (such as `t123`).

## Actions

- **Find incidents** (`list_incidents`): newest first; started since a day or a time back (`2026-12-01`, `now-7d`,
  `now-2h`), of a monitor, `ongoing`, `acknowledged` or `resolved`, or whose cause holds some words. Each is `{id,
  type, attributes, relationships}`; `attributes` has `name`, `cause`, `status` (`Started`, `Acknowledged`,
  `Resolved`), `url`, `started_at`, `acknowledged_at`/`acknowledged_by`, `resolved_at`/`resolved_by`, `metadata`;
  `relationships.monitor.data.id` is its monitor. Every page, up to 500.
- **Acknowledge an incident** (`acknowledge_incident`) and **Resolve an incident** (`resolve_incident`): credited to
  a team member's email, or any text (API when empty).
- **Find monitors** (`list_monitors`): all, by status (`up`, `down`, `paused`, `maintenance`...) or by the address
  checked; `attributes` has `pronounceable_name`, `url`, `monitor_type`, `check_frequency` and `status`.

## Triggers

- **An incident starts, is acknowledged or is resolved** (`incident`): each incident started in the last two days,
  asked for every minute - a run when it is first seen and again each time its `status` changes - for every monitor
  or one. The first poll only notes what is there.

## Not done

- Better Stack's outgoing webhooks: the reference does not show their body or any signature; the trigger asks
  instead.
- Making, changing and pausing monitors, heartbeats, status pages, on-call schedules, and incident comments.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - the last week's ongoing incidents
over two pages, an incident acknowledged and one resolved, the monitors that are down, a token that is not valid, and a
poll that runs a new incident and one whose status changed and passes one unchanged.

```sh
openduct app check apps/better_stack --bar 80
openduct app test apps/better_stack
```
