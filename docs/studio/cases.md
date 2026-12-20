# Kept cases: try a workflow before it is trusted

A change to a workflow that works today can break it tomorrow. **Kept cases** are inputs a workflow is tried on,
each with what is expected of its run. They are kept with the workflow, run with one command, and run by the studio
before the workflow goes live.

A case is a test run: **nothing is sent and no model is asked**. A step that would reach outside answers with a
stand-in - its own `sample`, an app's recorded example, or the answer the case gives it. So cases prove the
workflow's fixed steps - its formulas, branches, loops, code steps and the goal's measure - **not a model's
judgement**. Every place that shows cases' results says so.

## Writing a case

A case is a small file in a folder beside the workflow's file - `month-end.yaml` has `month-end.cases/`, and a file
there called `a-poor-month.yaml` is the case `a-poor-month`:

```yaml
# One invoice of two is paid in full: the goal is missed, and the run still ends well.
input: { scheduled_at: "2026-11-01T07:00:00Z" }   # what starts the run; the workflow's own sample when left out
answers:                                          # what a step gives in this case, in place of its stand-in
  invoices:
    status: 200
    body: { invoices: [{ number: INV-1001, amount: 500, open: 120 }, { number: INV-1002, amount: 80, open: 0 }] }
expect:
  goal: missed                                    # met, missed or not_measured
  steps:
    tally: { paid: 1, invoices: 2 }               # fields the step's result must have
```

- **`input`** is the event the run starts on. Without it the case runs on the workflow's own `sample`.
- **`answers`** gives a step its result by the step's name, in place of running it. The steps after it go on from
  that answer, so one workflow can be tried on a good month, a poor month and an empty one. An AI step that sorts
  (`classify`, `sentiment`) given an answer runs the steps of the category the answer names.
- **`fails`** makes a step fail, in the words given (`fails: { invoices: timed out after 30s }`), at once - no
  tries, no waiting. What the workflow does about a failed step is then what the case proves. To say what its
  request came to as well, give a record: `fails: { post: { error: no answer in time, kind: may_have_arrived } }`.
  `kind` is `not_sent`, `answered` (with its `status`: `{ error: busy, kind: answered, status: 503 }`) or
  `may_have_arrived`, and the step's result has it as `error_kind`, `error_status` and `may_send_twice`, as in a real
  run ([a write is never repeated blindly](runs.md#a-write-is-never-repeated-blindly)). In words only, its kind is
  `failed`.
- **`expect`** says what the run must come to. Left out, or `expect: finishes`, the run must end well.
  `ends: done`, `skipped` or `failed`; `goal: met`, `missed` or `not_measured` ([a goal with a number](goals.md));
  `steps:` the fields named steps' results must have - only the fields written are compared, at any depth.
- **`checks`** are comparisons on what a step gave, for answers that are not one fixed value:

  ```yaml
  checks:
    reply: { contains: refund }                         # the answer's text holds it (letters' case aside)
    kind: { field: category, equals: refund }           # a field of the step's result
    fields:
      - { field: json.order, pattern: "^[0-9]{4}$" }    # a regular expression
      - { field: json.total, within: 0.5, of: 120 }     # a number at most 0.5 away from 120
  ```

  With no `field`, a check reads the step's `text` when it has one, else its whole result. A field not found in the
  result is looked for in the answer's text read as JSON. A check is a comparison written into the case: no model
  is asked whether an answer is good.

- **`turns`** gives an AI agent step the model's recorded turns - what it said and which tools it called - so the
  agent's loop, tools and limits run for real with no model asked
  ([trying an agent without a model](ai-agents.md#trying-an-agent-without-a-model)). `answers` and `fails` may
  name one of the agent's tools, to give that tool its result or make it fail.
- **`conversation`**, in place of `input`, plays several messages, each a run in turn (at most 50): an `intake`
  step's record is held from one to the next, and its `turns` - each `says:` what the model read in a message, as
  JSON - are used one for each message whose words are read. A run that fails before the last is said; `expect` and
  `checks` are of the last run ([a conversation that fills in fields](intake.md#trying-it)).

A case can also live in the workflow itself, under `cases:` - a list, each with a `name` - where it is versioned
with the workflow and travels with a push or a promotion. A workflow carries at most 50 cases, 256 KiB in all;
larger sets stay as files. A case that names a step the workflow does not have is refused when the workflow is
read.

## Running the cases

```
$ openduct workflow test examples/cases/month-end.yaml --cases
case                result  what differed
the-sample-month    passed
a-poor-month        passed
accounting-is-down  passed
3 of 3 cases passed.
  the-sample-month: 3 of 4 invoices paid in full (75.0%) - target at least 75%: met
  a-poor-month: 1 of 2 invoices paid in full (50.0%) - target at least 75%: missed
Cases run on stand-ins: nothing is sent and no model is asked. They prove the workflow's fixed steps, not a model's judgement.
```

`--cases` runs the cases in the workflow and those of the folder beside it; `--cases <dir>` names another folder.
The command fails when a case fails, so a pipeline stops there. `openduct workflow check` says how many cases a
file has.

## Comparing two versions

```
$ openduct workflow compare month-end.yaml month-end-counts-part-paid.yaml --cases month-end.cases
...
case                new version  why
the-sample-month    same
a-poor-month        worse        it passed before and fails now: expected the goal missed, it was 2 of 2 invoices paid in full (100.0%) - target at least 75%: met
accounting-is-down  same
The new version is worse: 0 better, 2 the same, 1 worse of 3 cases.
```

Both versions run on the same cases. For each case the new version is **better**, the **same** or **worse**: first
by what the case expects (it passed before and fails now: worse), then by whether the goal was met, then by the
goal's own measure in the direction its target gives (`at least`: higher is better; `at most`: lower; `exactly`:
nearer). Measures are compared only when both versions hold their runs to the same target. The new version is
worse when any case is, and the command then fails; it is better when some cases are and none is worse.

## In the studio

A workflow's own cases (`cases:`) show in the window of what starts it, with **Run the cases**: which passed, and
what differed. `POST /api/workflows/<id>/cases/run` does the same for the definition sent, or the newest kept.

A workflow that is not saved yet can be tried the same way: `POST /api/test` with `{"definition": {...}}` is a
test run of the definition sent (on `input`, or its own `sample`), and with `"cases": true` its own cases are run
too. Nothing is saved or kept - a draft can be tried before there is a workflow to save.

**A workflow whose cases fail does not go live unseen.** Its cases are run when it is made live, when a change is
saved while it is live (such a change is live at once), and when a push, a promotion or a deploy would leave it live.
When one fails:

- in the studio, the person is shown which cases fail and what differed, and may make it live all the same;
- over the API, the request is refused (409) with `failing_cases`; `"confirm_failing_cases": true` is taken only
  from a person signed in - never from an API token, so not from the `openduct` step either;
- a push is refused as a whole (422), saying the case and what differed: push the workflow as a draft (`on: false`) and
  make it live in the studio.

A workflow with no cases is made live as before.

## The same cases, another model

A model can be swapped only if the outcome that matters holds. `openduct workflow compare-models` runs a
workflow's cases once for each model named, with its AI steps (Ask AI, classify, sentiment, extract, summarise, an
agent) asking that model, and sets the results side by side:

```
$ openduct workflow compare-models examples/cases/sort-a-message.yaml --cases --models small-1,large-1
model    cases passed  measure                tokens in  tokens out  time
small-1  1 of 2        1, goal met in 1 of 2  374        31          0.0 s
large-1  2 of 2        2, goal met in 2 of 2  374        34          0.0 s
  small-1 - where-is-my-parcel: expected the goal met, it was 0 order number found - target at least 1: missed
  small-1 - where-is-my-parcel: kind.category: expected "delivery", got "refund"
  small-1 - where-is-my-parcel: order.json.number: expected "2291", got null
Nothing was sent and no model was asked: each AI step gave the answer its case holds for that model (models: in the case), or for any (answers:). To ask the models, add --ask and their credentials.
The checks are comparisons written into the cases; no model graded another's answer.
```

The model names are whatever your service calls its models; `small-1` and `large-1` are examples. A model at
another service is written `name@credential`, and that credential's file is given too.

- **What is compared** is what the cases say: `expect` and `checks`, which are comparisons in code, the goal's
  measure added up over the cases, the tokens the models reported and the time. Nothing in the output ranks the
  models: the numbers are for a person to read against what the task is worth.
- **On recorded answers** (the default) nothing is sent. Each AI step gives the answer its case holds: for that
  model when the case has `models: { small-1: { answers: { step: ... } } }`, else its `answers`. A recorded
  comparison can be repeated with no model at hand, and the check itself tried.
- **Asking for real** happens only with `--ask` and the models' credentials: `--credential model=model.env` for each
  credential the AI steps name - a file only you may read (`chmod 600`) with `base_url=`, `api_key=` and, where the
  service needs it, `api=`. Then the AI steps' requests - and no other step's - are sent, masked as every request
  to a model is; every other step still answers with its stand-in, so no message is sent and no record written.
  Before the first request the command says how many tokens it is likely to send (an estimate from the requests'
  length; "unknown" when it cannot be said), and after the last how many the models reported.
- A credential used both by an AI step and by another step is refused: give the AI steps one of their own, so that
  only their requests can go out.
- `--prices <file>` adds what each model's tokens cost, by a price list you give (`currency:` and `prices:`, each a
  model with its `input` and `output` price for a million tokens). OpenDuct comes with no prices
  ([what a run cost](cost.md)).
- `--json` prints the results for a program to read.

A model grading another model's answers is not part of this: every judgement here is a comparison a person wrote.

## Replaying a kept run

A kept run can be put through a version of its workflow again: **the run's own input, with every step that reaches
outside answered from what that run recorded for it**. Nothing is sent, no model is asked, and the service the run
called is not called again. What comes out is compared with the kept run, step by step:

```
$ openduct workflow replay orders.yaml --run run.json
step      replay               what differed
customer  from the kept run
total     differs              total.due: was 180, now 200
told      from the kept run
The run ended done then and now.
Goal then: 180 - target at least 1: met. Now: 200 - target at least 1: met.
This version does not do the same with this record: 0 step(s) the same, 2 answered from the kept run, 1 different.
Nothing was sent and nothing is stored: outside steps were answered from the kept run, and the replay is not kept.
```

- **What runs again and what is answered.** A step that only works something out - set, a filter, a branch, a
  loop, a switch, a built-in code step, list and date steps - runs again on this version's formulas. Every other
  step - a request, an app's action, an AI step, an agent, a table, a file, a wait for a person - gives the result
  the kept run recorded for it, in the order it recorded them (a step in a loop gives its first result the first
  time, its second the second). A step that failed then fails now, in the same words.
- **What is said.** For each step: `same`, `differs` (with each field that changed: "was 180, now 200"), `from the
  kept run`, `not in the kept run` (this version has an outside step the run never made: it gives its test-run
  stand-in), `ran now, not then`, `ran then, not now`. Then how the run ended and its goal, then and now.
- **Where.** In the studio, a run's own page has **Replay on this version**; `POST /api/workflows/<id>/replay`
  with `{"run": "<id>"}` replays through the newest version, or through a `definition` sent with it (the editor's,
  not yet saved). On the command line the run is a file - one run as `GET /api/workflows/<id>/runs` gives it - and
  the command fails when the version does not do the same, so a pipeline can hold a change to "it still does what
  it did with last week's records".
- **What is stored.** Nothing. A replay is not a run of the workflow, is not in its history and is not kept.

A replay shows that a version does the same with a record it has already seen. It does not show what the version
does with a record it has not seen, and an AI step's answer in a replay is the kept run's, not a model's.

**A replay needs a run kept whole.** An installation that keeps no record values ([Keep nothing](keep-nothing.md))
has no input and no results to replay, and refuses, saying so; so does a workflow that hides its runs' values or
keeps only their steps. Nothing is kept there to make replays possible.

### Keep this run as a case

A run worth keeping - the awkward order, the month that went wrong - becomes a kept case with one act: **Keep as a
case** on the run's page (`POST /api/workflows/<id>/cases` with `{"run": "<id>", "name": "..."}`), or
`openduct workflow replay <file> --run run.json --keep-as <name>`, which writes the case into the folder beside the
workflow's file.

- The case holds the run's **input**, its outside steps' results in order (`recorded:`), a step that failed
  (`fails:`, with what its request came to when the run said it), and - as what is expected - how the run ended and
  whether it met its goal.
- **Every value is masked as a request to a model is**: e-mail addresses, phone numbers, card numbers, keys and
  the other values with a recognisable shape are replaced by placeholders before the case is written. Masking
  finds what has such a shape, not everything that is personal: read a case before you share it.
- **It is a person's act.** In the studio only a person signed in can do it - an API token cannot - and it is in
  the audit log. The case is saved into the workflow as a new version, and stays in every version from then on
  until it is taken out of `cases:`.
- **Never where nothing is kept.** An installation that keeps no record values refuses it, as it refuses a replay;
  so does a workflow that hides its runs' values.

## What cases do not do

- They do not ask a model. An AI step answers with its stand-in or with the case's `answers`; only
  `compare-models --ask`, with a model's credentials, asks one.
- They do not reach your systems. A case that passes says the workflow does the right thing with the answers it
  was given, not that the service will give those answers.
- A rollback to an earlier version is not held up by cases.
