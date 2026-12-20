# Skyvern

[Skyvern](https://www.skyvern.com) works a browser with an AI agent: a task described in plain words started on a
page, a saved agent run with its parameters, and a run's status, result and recording read back.

## Source

Written by hand from Skyvern's API description (OpenAPI, "Skyvern API" 1.0.0,
<https://www.skyvern.com/docs/api-reference/openapi.json>, its pages listed at <https://docs.skyvern.com/llms.txt>),
read on 2026-12-19. Labels and descriptions are our own words.

## Signing in

The API key is at <https://app.skyvern.com/settings>. It is sent in the `x-api-key` header, to Skyvern Cloud
(`api.skyvern.com`).

## Actions

- **Start a browser task** (`create_task`): `prompt` says what to do and what to bring back; `url` where to start.
  Skyvern answers at once with the run's id (`run_id`, `tsk_...`) and goes on in the background.
- **Look up a run** (`get_run`): `status` is `created`, `queued`, `running` or `paused` while it goes on, then
  `completed`, `failed`, `terminated`, `timed_out` or `canceled`; `output` is what it brought back.
- **Cancel a run** (`cancel_run`).
- **List runs** (`list_runs`): what Check asks.
- **Run a saved agent** (`run_agent`): by its id (`wpid_...`), with its `parameters`.
- **List saved agents** (`list_agents`).

To wait for a task, look the run up every so often until its status is one of the five final ones.

## Limits

- **A task or an agent's run is not safe to start twice**: the description names no idempotency key, so a step that
  may have arrived is not tried again on its own.
- The engine is Skyvern's default (`skyvern-1.0`, which its description calls a legacy engine) unless `engine` says
  another.
- The two lists read one page, 10 runs or agents unless `page_size` says; the description gives no most.
- Proxy locations work in Skyvern Cloud only, the description says. A Skyvern of your own (another address) is not
  reached: the app names `api.skyvern.com` alone.
- Sign-in and file download tasks, browser sessions and profiles, stored credentials, schedules, file uploads, a
  run's artifacts and timeline, and making or changing agents are not done.
- A refusal other than 422 has no documented body: the step says its status and whatever words come.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action and a refusal (422, `{detail: [{loc, msg, type}]}`), with made-up
runs and agents shaped as the description's schemas.

```sh
openduct app check apps/skyvern --bar 80
openduct app test apps/skyvern
```
