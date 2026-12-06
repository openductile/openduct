# Healthchecks

Cron job monitoring with [Healthchecks.io](https://healthchecks.io) or your own Healthchecks: a job's start, success,
failure or exit status pinged with its log, the checks listed, read, made and paused, and a run when a check's status
changes.

## Source

Written by hand from Healthchecks.io's documentation (read 2026-12-04): the Management API
(<https://healthchecks.io/docs/api/>), the Pinging API (<https://healthchecks.io/docs/http_api/>) and the self-hosted
configuration (<https://healthchecks.io/docs/self_hosted_configuration/>: pings at `SITE_ROOT` + `/ping/`). Labels
and descriptions are our own words.

## Signing in

- **Healthchecks.io: a project's API key** - **Project Settings** → **API Access** → **Create API key**. Each key is
  for one project; a read-only key lists and reads checks only. Pinging needs no key (the check's uuid is its
  secret), so a credential with no key pings only.
- **Your own Healthchecks** - its address (its `SITE_ROOT`, such as `https://hc.example.com`) and a project's API key.

## Actions

- **Ping a check** (`ping`): success (no `signal`), `start`, `fail`, `log`, or an exit status (`0` success, `1`-`255`
  failure), with text kept as the ping's log (the first 100 kB) and an optional run id (`rid`) matching a start with
  its end. By the check's uuid, or the project's ping key and the check's slug (`key/slug`). Healthchecks answers 200
  even when no check has that address: that answer (`OK (not found)`) fails the step.
- **List checks** (`list_checks`): by slug or tag, each with `status` (`new`, `up`, `grace`, `down`, `paused`),
  last and next ping, number of pings, timeout or schedule, and its ping address.
- **Get a check** (`get_check`): one check by uuid.
- **Make a check** (`create_check`): expected every `timeout` seconds or on a cron `schedule` in a time zone, with
  grace time, tags and alerts (`channels`: `*` for all). With `unique` (such as `["name"]`) the check already there
  with that name is changed and given back instead of a new one made.
- **Pause or resume a check** (`pause_check`): `to: pause` or `to: resume`.

## Triggers

- **A check's status changed** (`check_status_changed`): polls the checks (every five minutes unless the workflow
  says) and runs for each one whose status changed since the poll before - down, up again, in its grace time, paused.
  The first poll notes what is there and runs nothing. Healthchecks' own webhook integration is set up on pages that
  need signing in, whose placeholders the public docs do not list, so it is not used.

## Not done

- Deleting checks, a check's pings and their logs, status flips, integrations and badges.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a success ping with a log, a
failure by exit status to a self-hosted Healthchecks, a ping to no check, the checks by tag, one check, one made, one
paused, a read-only key refused, and a poll that finds a check gone down.

```sh
openduct app check apps/healthchecks --bar 80
openduct app test apps/healthchecks
```
