# Workiz

Jobs in [Workiz](https://www.workiz.com/), the field service app: listed by day, read, booked, rescheduled or moved
along, noted on, and the jobs its automations send.

## Source

Written by hand from Workiz's Developer API 2.0 description at <https://developer.workiz.com/> (its OpenAPI), read on
2026-12-04: server `https://api.workiz.com/crm/api`, `Authorization: Bearer <API key>`, `GET /v2/jobs` with
`dateProperty`, `dateOperator` and `date`, `GET` and `PUT /v2/jobs/{id}`, `POST /v2/jobs`,
`POST /v2/jobs/{jobId}/notes`, refusals as `{statusCode, message, error}`, and the job webhook an automation posts
(`{trigger: {type, timestamp}, data, metadata}`). Labels and descriptions are our own words.

## Signing in

**An API key**: in Workiz, **Settings** → **Integrations** → **Developer**, the **v2** tab → **Create New API Key**
(your plan may need the developer add-on turned on first). Give the key only the permissions the workflow needs.

For the trigger, also fill in **the webhook auth key**: `Bearer`, a space, then the auth key you give the automation
(below).

## Actions

- **List jobs** (`list_jobs`): by their scheduled day (or end day, or when made or changed): from a day onwards, or
  between two days (`from` and `to`); only open (`open: true`) or only closed ones. Without days, Workiz gives the last
  30 days. Dates come as `YYYY-MM-DD HH:MM:SS`.
- **Get a job** (`get_job`): name, status, schedule, type, totals, the client with address and phones, the team and
  the line items.
- **Book a job** (`create_job`): a job type, an existing client (`client_id`) or a new one (name, email, 10-digit phone,
  address), a start and end (unscheduled when not given), time zone, name and what to do.
- **Change a job** (`update_job`): new start and end, status (`Submitted`, `In progress`, `Pending`,
  `done pending approval`, `Canceled`, `Done`), name or description. What is not given stays as it is; Workiz rounds
  times to the nearest quarter hour.
- **Add a note to a job** (`add_job_note`): up to 1,000 characters. Workiz marks job notes as beta.

## Triggers

- **A job from a Workiz automation** (`job_event`): in Workiz, **Automation Center** → a new automation on a job event
  (such as *Job created* or a status change), conditions if you like, and the action **post webhook** to the address
  OpenDuct shows, with an **auth key**. Workiz sends that key as `Authorization: Bearer <key>`; a delivery without it,
  or with another, runs nothing. A run gets `trigger_type` (such as `job_created`), `triggered_at` and `job` (the job as
  **Get a job** gives it). Filter by event names with `events`.

## Not done

- Leads, estimates, invoices, payments, clients on their own, time sheets, inventory and the other webhooks (leads,
  invoices, estimates, calls, tasks).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up jobs - a day's open jobs over two pages,
one job read, one booked, one moved to another day, a note added, a refusal in Workiz's words, and an automation's
delivery with the right and a wrong auth key.

```sh
openduct app check apps/workiz --bar 80
openduct app test apps/workiz
```
