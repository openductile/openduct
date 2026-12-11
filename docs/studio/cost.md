# What a run cost

Every run that asks a model keeps how many tokens went in and came out, and which model used them. With a price
list, each run also says what that came to in money:

```
13 AI tokens (9 in, 4 out) - about 1.7 cents (prices set 2026-12-06)
```

## The price list

OpenDuct comes with **no prices**. A service's prices change, differ by contract and are not ours to state, so the
list is empty until the installation's admin sets it - in the studio under **Settings, Prices**, or:

```
PUT /api/installation/prices
{ "currency": "USD",
  "prices": [ { "model": "small-1", "input": 0.15, "output": 0.60 },
              { "model": "large-1", "input": 3, "output": 15, "cache_read": 0.3, "cache_write": 3.75 } ] }
```

- A price is for **a million tokens**, in (`input`) and out (`output`), in the list's one `currency` (three
  letters). The model names are the names your service knows its models by; `small-1` and `large-1` are examples.
- `cache_read` and `cache_write`, when a price has them, are what a million tokens in cost that the service read from
  its cache, and wrote to it ([an agent's cache](ai-agents.md)). Without them those tokens are priced as `input`.
- Each price keeps **the day it was set**, and every figure worked out from it says so. A price saved again
  unchanged keeps its day; a changed one is dated the day it changed. `set` can be given (`"set": "2026-11-01"`)
  for a price agreed earlier.
- A model is priced by its name as the run recorded it: the same name, or else the longest name in the list that
  the model's name begins with - a service often answers under a dated name (`small-1-2026-10-01` for `small-1`).
- Only the installation's admin (or an Admin API token the admin made) changes the list; anyone signed in may read
  it (`GET /api/installation/prices`). The change is in the audit log. Saving an empty list (`{"prices": []}`)
  goes back to tokens only.

## How the sum is made

`tokens in x input price + tokens out x output price`, over a million, for each AI step of the run, by the model
that step used - the tokens in a step's `usage` says were read from a service's cache (`cache_read_tokens`) or
written to it (`cache_write_tokens`) at `cache_read` and `cache_write`, when the price gives them. It is said as
"about", to two figures that count: it is your price list applied to the counts the models reported, not an
invoice. A service's other rules - batch prices, a minimum charge - are not in it.

**Money is worked out when a run is read and never kept with it.** A run keeps its counts; the list is applied
each time the run is shown. So a price put right puts every figure right, earlier runs' too, and with no list a
run shows tokens only.

- A run whose models have no price in the list shows its tokens and no sum.
- When some of a run's models have a price and some do not, the sum says what it leaves out: "about 0.45 cents
  (prices set 2026-11-01; not counting 1250 tokens of models with no price)".
- A test run asks no model and costs nothing.

## Where it shows

- **A run's page**: its tokens, the sum, and the day the prices were set.
- **A workflow's metrics** (`GET /api/workflows/<id>/metrics`): `cost` holds the tokens of its runs that asked a
  model - `tokens_in`, `tokens_out`, `runs` - in all and for each day (`by_day`, UTC), with `amount`, `currency`,
  `prices_set` and `says` where there are prices. `priced` says whether a list is set.
- **The API** (`GET /api/runs`, `GET /api/workflows/<id>/runs`): each run's `cost`, the same fields. A run that
  asked no model has none; nor has any run while the list is empty - its steps' `usage` still holds its tokens.
- **The `openduct` step**: `list_runs` and `get_run` give each run's `cost`; `metrics` gives the totals by day -
  enough for a workflow that reports what the workspace's AI steps cost this week.
- **`openduct workflow compare-models --prices <file>`**: what each model's tokens cost on the same cases, by a
  price file of the same form (YAML or JSON) ([kept cases](cases.md#the-same-cases-another-model)).

## The cost of one

When a workflow's goal counts something - its measure is a whole number above zero
([a goal with a number](goals.md)) - and there are prices, a run also says the cost of one: "about 0.85 cents each
(tickets answered)". The workflow's metrics say it over its runs, when every one of them counted. A goal that is a
share, or a run with no goal, has no cost of one: nothing is divided by a number that is not a count.

## Holding what models cost to a most

A workflow can say the most its model calls may cost, in the price list's currency - in one run, and in one day
(UTC) - and an agent step the most its own calls may cost in one run:

```yaml
name: Answer tickets
budget: { per_run: 0.50, per_day: 20 }
steps:
  - name: helper
    agent:
      credential: model
      input: "{{ value.text }}"
      max_cost: 0.25
```

- **Before each call to a model**, the run is checked: a run whose calls came to its `per_run`, or a workflow whose
  calls today came to its `per_day`, asks no model again. The step that would have asked fails, and the run with it,
  saying which most it reached and what the calls came to: "budget.per_run: this run's model calls came to about 52
  cents, its most is 0.5 USD - it was stopped before asking a model again". It goes where any failed run goes
  (`on_failure`).
- **An agent's `max_cost`** is checked before each of its turns, as `max_total_tokens` is: "the agent's model calls
  came to about 26 cents, its most is 0.25 USD (max_cost)". Its record keeps the turns it took.
- **Every model needs a price.** A workflow with a budget, or with an agent that has `max_cost`, does not ask a model
  with no price in the list: the call is refused before it is sent, saying so. With an empty list, the run fails
  before its first step. A model that answers under a dated name of its own is priced as the model asked.
- **What is counted** is what each answer's tokens cost by the list, worked out as in [how the sum is
  made](#how-the-sum-is-made). A call under way is not cut off, so a run, or a day, can end a little over its most -
  by what the calls under way when it was reached cost. A service that reports no tokens (a picture made, a
  recording written out) counts nothing.
- **A day's spend** is shared by every run of the workflow on every node: each run reads it before each step and adds
  what its calls cost after each step, in a turn of its own, so two runs adding at once both count. A run going at
  once on another node is seen at its next step. It is kept with the data tables, under the workspace and the
  workflow, for today and yesterday; earlier days are let go of. An installation that keeps no record values keeps
  none: a workflow with `per_day` is refused there, saying it needs Keep run data and tables; `per_run` and
  `max_cost` hold in every installation, as they keep nothing.
- A test run asks no model and is held to nothing. A run that waits counts what its steps before the wait cost when
  it goes on.

## What is kept

Token counts and the name of the model that used them are kept with a run in every history - whole runs, runs
kept as steps only, and an installation that keeps no record values ([Keep nothing](keep-nothing.md)): they are
counts and a name from the workflow's own settings, not values of the record. A model's name is kept only when it
has the shape of one (letters, digits and `. _ : / @ -`, at most 120 characters).
