# Browser Use

[Browser Use](https://browser-use.com) Cloud's agent at work in a browser of its own: given a task in words - "fill
this portal's order form, but do not send it" - it opens pages, reads them and acts on them, and answers in words or
as a record of the shape asked for. A run is started and then followed until it ends; a follow-up in the same session
goes on from where the last run left off, on the same page while its browser is kept open.

## Source

Written by hand from Browser Use Cloud's API V4 reference, <https://docs.browser-use.com/cloud/api-v4/runs/create-run>
and its pages Get Run, Get Run Status and Cancel Run, and the guides Sessions, Human in the loop, Profiles and EU
deployment, read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

- **An API key (US)** (`browser_use`): in [cloud.browser-use.com](https://cloud.browser-use.com), Settings → API Keys;
  it starts with `bu_`. It is sent as `X-Browser-Use-API-Key`, with no `Bearer`.
- **An API key of the EU deployment** (`browser_use_eu`): made in [cloud.eu.browser-use.com](https://cloud.eu.browser-use.com);
  requests go to `api.eu.browser-use.com`.

A site the agent must be signed in to is best signed in to once in a **browser profile** (Dashboard → Profiles, or
Browser Use's guide to syncing a local login), then named in each run as `profile_id`: no password then passes through
the workflow.

## Actions

- **Start a run** (`start_run`, the default): the task in words, and optionally the session to continue
  (`session_id`), a profile (`profile_id`), how long the browser stays open after the run for a follow-up on the same
  page (`keep_alive`, 120 to 14400 seconds; kept time is billed as browser time), a JSON Schema for the answer
  (`output_schema`), the model, and a budget (`max_cost_usd`; a new session's is $25). It answers at once with the
  run's `id`, `status` and `sessionId`. A run spends the project's credit, so this is a write: a preview shows it and
  does not send it.
- **Get a run's status** (`get_run_status`): only `queued`, `dispatching`, `running`, `completed`, `failed` or
  `cancelled` - the cheap one to ask until a run has ended.
- **Get a run** (`get_run`): its status, its answer in words (`result`), the record its schema asked for (`output`),
  its `error`, and what it cost (`totalCostUsd`).
- **Cancel a run** (`cancel_run`): stops a run that has not ended; one that has is given as it is.

Browser Use sends no webhooks for API V4 runs: a workflow follows a run by asking for its status, with a wait between.

## Not done

Secret bindings and 1Password vaults (their values would pass through the workflow; use a profile), files and
workspaces, a run's events and live view, sessions' queue, sharing and costs, profiles, browsers and network
policies, and the V2 and V3 APIs.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, a follow-up on the EU deployment, and a refusal (a
`keepAlive` below 120), with made-up data.
