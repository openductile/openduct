# Toggl Track

Time tracking in [Toggl Track](https://toggl.com/track/): you and your workspaces, clients (with their notes) and
projects listed, your time entries found with their client and project, the running timer read, time added, a timer
started and stopped, clients added, and a run for each change to time entries, projects or clients.

## Source

Written by hand from Toggl's Track API v9 description (the Swagger file linked from
<https://engineering.toggl.com/docs/track/openapi/>), its "Authentication" page
(<https://engineering.toggl.com/docs/track/authentication/>) and its Webhooks guides - overview, event filters,
validating received events, URL endpoint validation and request examples
(<https://engineering.toggl.com/docs/track/webhooks_start/>) - with the event's shape (`metadata.model`,
`metadata.action`, `payload`) from Toggl's earlier webhooks page (<https://github.com/toggl/toggl_api_docs>), all read
on 2026-12-04. Labels and descriptions are our own words.

## Signing in

**Your API token**: in Toggl Track, **Profile settings** → **API Token**. It is sent as the user name of HTTP basic
sign-in, with `api_token` as the password. **A secret for webhooks** (only for the trigger): any secret of your
choice, typed both here and as the webhook's secret in Toggl.

## Actions

- **Who you are** (`me`) and **List workspaces** (`list_workspaces`): the ids the other actions need.
- **List clients** (`list_clients`), with their notes - a place to write down a client's retainer - and **Add a
  client** (`add_client`).
- **List projects** (`list_projects`): with their client, estimate and the hours tracked on them in all.
- **Find your time entries** (`find_time_entries`): the token's person's entries between two days, with their project
  and client by id and name, and duration in seconds.
- **Your running timer** (`current_time_entry`), **Add time, or start a timer** (`add_time_entry`; sent as created
  with OpenDuct) and **Stop a timer** (`stop_time_entry`).

## Triggers

- **A time entry, project or client changed** (`change`): in Toggl Track, as a workspace admin, **Integrations** →
  **Webhooks** → **Create Webhook**: the events, this workflow's address, and the credential's secret. Toggl checks
  the address at once with a PING; it is answered with its `validation_code`, so the webhook is validated. Each event's
  `X-Webhook-Signature-256` (`sha256=` and the HMAC-SHA256 of the body) is checked.

## Not done

- Other people's time entries: Toggl's Reports API (summary and detailed reports, for a whole workspace) does not
  describe its answers, so it is left out; Find your time entries reads the token's person's own.
- Tasks, tags, groups, organizations, timesheets, expenses, changing or deleting time entries, projects and clients,
  and making webhooks through the API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - you and your workspaces, clients
and projects listed, a client added, this week's entries found, the running timer (and none), time added, a timer
stopped, a refusal in Toggl's words, a signed time entry change, Toggl's PING answered with its validation code, a
forged delivery refused and a change not asked for.

```sh
openduct app check apps/toggl_track --bar 80
openduct app test apps/toggl_track
```
