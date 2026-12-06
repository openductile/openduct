# SIGNL4

Alerts for the people on duty through [SIGNL4](https://www.signl4.com) - a machine down, a freezer too warm, an
urgent ticket - raised, acknowledged, closed and looked up from a workflow, and who is on duty.

Written by hand from SIGNL4's own API descriptions, fetched 2026-11-28 (OpenAPI 3.0, copyright Derdack GmbH, no
open licence: labels and descriptions are our own words):

- the REST API V2: <https://connect.signl4.com/api/docs/v2/swagger.json>
  (reference: <https://connect.signl4.com/api/docs/index.html>);
- the inbound webhook: <https://connect.signl4.com/webhook/docs/v1/swagger.json>.

## Signing in

- **An API key** (`signl4`): in the SIGNL4 portal, **Integrations → API Keys**. It goes in the `X-S4-Api-Key`
  header. Every action but Send an event uses it.
- **A team's webhook secret** (`signl4_webhook`): the last part of the team's webhook address
  (`https://connect.signl4.com/webhook/<team secret>`). Only Send an event to a team uses it.

SIGNL4 also offers OAuth 2.0, with client credentials its support gives out on request; it is not set up here.

## Actions

- **Raise an alert** (`create_alert`, the default): a title, what happened, a severity, a category, an id from
  another system, and more details as `{name, value}` pairs.
- **Send an event to a team** (`send_event`): any fields of your choice to the team's webhook; SIGNL4 raises the
  alert. `X-S4-Service`, `X-S4-Location`, `X-S4-AlertingScenario` (`single_ack`, `multi_ack`, `emergency`),
  `X-S4-ExternalID`, `X-S4-Filtering` and `X-S4-Status` (`new`, `acknowledged`, `resolved`) steer it, as SIGNL4
  documents.
- **List alerts** (`list_alerts`), **Look up an alert** (`get_alert`).
- **Acknowledge an alert** (`acknowledge_alert`), **Close an alert** (`close_alert`), **Add a note to an alert**
  (`annotate_alert`): each in a person's name, by their id.
- **List teams** (`list_teams`), **Look up a team** (`get_team`), **List a team's categories** (`list_categories`).
- **List people** (`list_users`), **Look up a person** (`get_user`).
- **Look up whether a person is on duty** (`get_duty_status`), **Put a person on duty** (`punch_in`), **Take a
  person off duty** (`punch_out`).

## Triggers

- **A new alert** (`new_alert`): asks for the alerts every minute and starts a run for each one not seen before.

## Not done

- Attachments, and notes that are pictures, sound or files.
- SIGNL4's outbound webhooks (it calls an address when an alert changes): the description names no signature on
  them, so they cannot start a workflow here; the trigger asks instead.
- The webhook's query parameters that map another system's status fields (`ExtIdParam`, `ExtStatusParam`, ...).
- Duty schedules, shifts, alerting patterns, templates, remote actions, scripts, prepaid balance and
  subscriptions.
- Signing in with OAuth 2.0.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the descriptions' schemas (`tests/`), with made-up ids and keys. The refusal's words are
the description's own for a 404 on an alert ("No alert with id was found."); the description gives the shape of a
refusal's body (`message`, `details`, `code`), not its exact words.

```sh
openduct app check apps/signl4
openduct app test apps/signl4
```
