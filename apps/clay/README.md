# Clay

[Clay](https://www.clay.com) enriches people and companies - work emails, job titles, company details - with its
functions and workflows. Here they run on up to 100 records at a time and their results are read back; the
workspace's credits can be checked first.

## Source

Written by hand from Clay's Public API description, <https://developers.clay.com> (its openapi.json), read on
2026-12-04: the `clay-api-key` header, `/me`, `/credits/balance`, `/routines`, `/routines/{routine_id}/run` and
`/routines/run/{routine_run_id}/results`, and the `{message}` refusal. Labels and descriptions are our own words.

## Signing in

**An API key** (`clay`): Clay's *Settings → Account → API keys*. Running a function or workflow spends the
workspace's credits, as it does in Clay.

## Actions

- **List functions and workflows** (`list_routines`): each one's id, name, whether it can run and the inputs it
  takes (`input_schema`).
- **Run a function or workflow** (`run_routine`) on 1 to 100 records, each `{id, inputs}` - the id is one's own, to
  match the results to the records. It gives back a `routine_run_id` while the run goes on.
- **Get a run's results** (`get_run_results`): `status` `in_progress` (with the records done so far) or `complete`,
  and each record's `result` or `error` by its id; 100 at a time, the next ones with `cursor`. A workflow waits a
  while after starting a run, then reads its results.
- **Who the key belongs to** (`get_me`) and **Get the workspace's credits** (`get_credit_balance`).

## Not done

Batch runs over uploaded files, the search endpoints, table queries, audit logs, privacy deletes and workflow-run
queries.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, a run still going and
a refusal.

```sh
openduct app check apps/clay --bar 80
openduct app test apps/clay
```
