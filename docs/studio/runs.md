# Runs: failures, data, what is kept and time saved

Each workflow keeps its runs in a history: the **Runs** page lists them, a workflow's page shows its own, and the
dashboard counts them. A few settings at the top of a workflow - in the studio, in the window of what starts it -
say what happens to its runs beside its steps.

## One workflow for the failures of many

A workflow that looks after failures - tells the team, opens a ticket - is written once and serves every workflow
that sends it their failed runs:

1. Give it the trigger **When one fails**, and choose **Those sent here**.
2. In each workflow whose failures it should look after, choose it under **When a run fails, also send it to**.

```yaml
# The workflow that looks after failures.
name: Tell the team
trigger: failed            # or { failed: {} }: the failed runs sent here
steps:
  - name: tell
    slack:
      action: send
      credential: team-slack
      channel: "#alerts"
      text: "{{ trigger.name }} failed at {{ trigger.step }}: {{ trigger.error }}"
```

```yaml
# Each workflow it looks after.
name: Orders to the CRM
trigger: webhook
on_failure: tell-the-team   # the id of the workflow above
time_saved: 5m
steps:
  - name: add
    http: { method: POST, url: "https://crm.example/api/orders", json: { id: "{{ value.id }}" } }
```

Its run gets the failed run's record as `value`, and in `trigger`: `name` and `workflow` (the workflow it failed
in), `run` (which run), `step` (the step it failed at), `error` (why), `at` and `original` (how the failed run
started). The record still goes to CatchErr, to run again once the cause is fixed.

- Only a workflow of the same workspace, started by **When one fails** with no workflow named, can be chosen; the
  studio refuses anything else when the workflow is saved.
- A failed run is sent on as it is kept, before its place is committed: a crash repeats it rather than lose it. If
  the workflow it goes to is off, the failures wait for it.
- A workflow that looks after failures and fails itself can send its own on; such a chain stops after 3.
- **When one fails** with a workflow named (*One workflow's*) still runs for every record that one workflow sets
  aside, without that workflow saying so.

## A run's own data: Save with the run

A **Save with the run** step (`run_data`) keeps a few values with the run - an order's number, a customer's id - so
its runs can be found by them later.

```yaml
- name: label
  run_data:
    order: "{{ value.id }}"
    customer: "{{ value.customer_id }}"
```

The values are shown with the run, and the **Runs** page finds runs by them: type `order=A-1` in its search (or
`customer:c-9`; several at once all must match, letters' case aside). Other words in the search find runs by their
workflow, trigger and error, as before. The studio looks through each workflow's last 5,000 runs for them; the API
takes the same as `GET /api/runs?data.order=A-1&status=failed` (or `/api/workflows/<id>/runs?...`).

- At most 10 names a run, each of letters, digits, `_` and `-` (starting with a letter, at most 50 characters); a
  value is cut at 255 characters. A later step saving the same name replaces its value.
- The values are shown even when the workflow hides its runs' values (below): save no personal data with a run.
- Its result is the values it saved, as any step's.

## What a workflow's runs keep

An installation can keep no values at all, whatever its workflows say: see [Keep nothing](keep-nothing.md). Keeping
run data and tables, by default a run is kept whole - what started it, each step's result, what it logged - for 14
days. The installation and each workflow can say otherwise:

```yaml
keep_runs:
  for: 30d            # how long: 1h to 366d
  most: 1000          # the newest runs kept: 10 to 1,000,000
  successful: steps   # all (the whole run) or steps (only its steps)
  failed: all
  by_hand: steps      # runs started by hand: the Run button, Run for real
```

- **Only its steps** (`steps`): the run keeps how it ended, the step it ended at, how long it took, the data it saved
  and each step's name, kind, tries and time - never what started it, a step's result, what it logged, or an error's
  words (an error can quote a service's answer). What a webhook's caller was answered with (a *Respond to webhook*
  step's result) is kept: the caller's wait reads it. A run started by hand follows `by_hand`; any other run
  `successful` or `failed` by how it ended.
- A chat and a workflow offered as a tool keep their successful runs whole - their answers and conversations are read
  from them; a workflow file that says otherwise is refused.
- **How long** is the history's own retention, set as the workflow starts running; **how many** is kept by taking the
  oldest runs away as new ones come, every 64 runs (so a history can hold up to 63 more).
- **The installation** says what a workflow leaves out: `openduct start --keep-runs for=30d,most=5000,successful=steps`
  (or `OPENDUCT_KEEP_RUNS`), the same names. A workflow's own settings win.
- What is set aside in **CatchErr** is not touched: it is kept until it is run again.

## Runs shown without their values

`hide_values: true` (**Hide its runs' values**) keeps a workflow's runs as they are, but the studio and its API show
only their steps: how each ended, its tries and time, the data saved with the run - never what started the run, a
step's result, what it logged, or an error's words. So do the dashboard's recent runs, CatchErr's list, and the runs
of a workflow that looks after its failures. A preview on its last real record is refused (preview the sample input
instead).

The values are still kept with the run - a webhook's answer, a chat's conversation and a tool's answer are read from
them - for as long as its runs are kept. To keep none, use `keep_runs` as well. A test run in the editor shows
everything it does: it runs the sample input, not a real record.

## Time saved

`time_saved: 5m` (**Each run saves a person**) says how long a person would spend doing by hand what one run does
(`90s`, `5m`, `1h`, or a number of minutes; at most 8 hours). Each run that ends well (not one that fails or stops at
a filter) counts it, as the workflow said when it ran. The dashboard shows the total for the period chosen - for the
workspace, and for each workflow in its table - and the overview across a person's workspaces.
