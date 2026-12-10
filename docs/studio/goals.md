# A goal with a number

A run that ended "done" says the steps ran. It does not say the work was done. A workflow can say what it is for,
with a number, and each run then records whether it got there:

```
412 of 415 invoices paid in full (99.3%) - target at least 95%: met
```

## Setting it

A `goal` sits at the top of a workflow, beside `on_failure` - in the studio, in the window of what starts the
workflow.

```yaml
goal:
  what: Every invoice of the month is paid in full   # in plain words
  measure: "{{ steps.tally.paid }}"                  # a formula that gives a number
  of: "{{ steps.tally.invoices }}"                   # optional: the total the measure is out of
  target: at least 95%                               # at least / at most / exactly, then a number
  unit: invoices paid in full                        # optional: what is counted
  on_missed: tell-finance                            # optional: the workflow a run that missed is sent to
```

- **`measure`** is a formula over the run's own steps, as any other field's. It must give a number (text that is a
  number counts).
- **`of`** makes the measure a share: the sentence says "412 of 415" and the percentage. A target with `%` is held
  against that share and needs `of`; a plain target (`at least 400`) is held against the measure itself.
- **`target`** is `at least`, `at most` or `exactly`, then a number: `at least 95%`, `at most 3`, `exactly 0`.
- A single number works alone: `measure: "{{ steps.queue.waiting }}"`, `target: at most 3`, `unit: tickets waiting`
  gives "2 tickets waiting - target at most 3: met".

`openduct workflow check` reads the goal with the rest of the file and says what is wrong in plain words - a target
it cannot read, a `%` with no `of`, a measure that is not a formula - and prints the goal when it reads:

```
goal: Every invoice of the month is paid in full - target at least 95% invoices paid in full
```

## What a run records

A run that ends well is measured once, at its end. Its record gets a `goal`:

```json
"goal": {
  "status": "met",
  "what": "Every invoice of the month is paid in full",
  "value": 412, "of": 415, "share": 99.28,
  "target": "at least 95%", "unit": "invoices paid in full",
  "says": "412 of 415 invoices paid in full (99.3%) - target at least 95%: met"
}
```

- `status` is `met`, `missed` or `not_measured`. A run is not measured when the formula gives no number - a step it
  reads did not run, gave text, or the total was 0 - and `why` says which, in words that hold no value of the run's.
- A run that failed, stopped at a filter or is still waiting has no `goal`: there is nothing to measure yet.
- The check is a formula and a comparison. No model is asked whether the goal was met.
- A share is said to one decimal, or to as many as it takes for the rounded number to tell the same story as the
  exact one: 94.96% against "at least 95%" is said as 94.96%, not 95.0%.

**A missed goal does not fail the run.** A failed run is set aside to run again, and running it again would repeat
what it already sent. A run that missed its goal is `done`, with `"status": "missed"` in its goal.

## When a goal is missed

`on_missed` names a workflow of the same workspace started by **When one fails** with no workflow named - the same
kind of workflow that looks after failures ([runs](runs.md)). A run that missed is sent to it once. Its run gets
the record that started the run as `value`, and in `trigger`: `name` and `workflow`, `run`, `step` (`goal`), `error`
("goal missed: 300 of 415 invoices paid in full (72.3%) - target at least 95%: missed") and `goal`, the measured
goal with its numbers.

```yaml
name: Tell finance
trigger: failed
steps:
  - name: tell
    slack:
      action: send
      credential: team-slack
      channel: "#finance"
      text: "{{ trigger.name }}: {{ trigger.error }}"
```

## Where it shows

- **The Runs page and a workflow's runs**: each run's line says "goal met" or "goal missed" and the sentence; the
  run's own page says it under how the run ended.
- **A workflow's metrics** (`GET /api/workflows/<id>/metrics`): `goal` counts its measured runs - `met`, `missed`,
  `not_measured`, `met_percent` - in all and for each day (`by_day`, UTC, with the day's measured numbers added up
  as `value` and `of`), with the latest run's sentence. It is null for a workflow with no goal.
- **The API** (`GET /api/runs`, `GET /api/workflows/<id>/runs`): each run's `goal`, as above.
- **The `openduct` step**: `list_runs` and `get_run` give each run's `goal`; `metrics` gives the counts.
- **A test run** (`openduct workflow test`, `POST /api/workflows/<id>/test`): the goal is measured on the sample, so
  the formula can be tried before the workflow is live.
- **The process metrics** (`/metrics`): `openduct_workflow_goals_total{result="met"|"missed"|"not_measured"}`,
  totals only, as the other counters are.

## What is kept

The measured numbers and the sentence are kept with the run as its times and counts are: in a history that keeps
only a run's steps, for a workflow that hides its runs' values, and in an installation that keeps no record values
([Keep nothing](keep-nothing.md)). Only the formula's own words for why it could not be worked out are left out
there, because an error can quote a value.

So **a measure is a count or a share of the run's records, never a record's own value**: `CountRows(...)`, a tally
a step made, a sum over the month. A measure of `{{ value.amount }}` would keep one customer's amount where nothing
else of the record is kept. The same holds for `what` and `unit`: they are plain words, and a formula in them is
refused.
