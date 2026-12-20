# Steps at the same time, steps tried until good, and undo

A workflow's steps run one after another. Two ways let several go at the same time: a **parallel** step's branches,
and a loop whose items go **at once**. A **repeat** step tries its steps again until what they gave is good. A step's
**undo** runs when a later step makes the run fail.

A workflow that other workflows run (`run_workflow`), the website calls and agents use as a tool can say what it takes
and answers once, held for every caller - its input checked before anything runs, an empty answer failing rather than
passing, a retry's key, the version in each answer: see [shared workflows](shared-workflows.md).

## Branches at once: parallel

```yaml
- name: both
  parallel:
    branches:
      prices:
        - name: price
          http: { url: "https://prices.example.com/{{ value.sku }}" }
      stock:
        - name: stock
          http: { url: "https://stock.example.com/{{ value.sku }}" }
        - name: low
          set: { low: "{{ steps.stock.body.count < 5 }}" }
- name: offer
  set: { price: "{{ steps.price.body.amount }}", low: "{{ steps.both.stock.low.low }}" }
```

- **2 to 10 branches**, each a name (letters, digits and `_`) and its steps, which run one after another as a
  workflow's do; a branch with no steps yet gives an empty result. In the studio: *Branches at once*, its branches
  side by side on the canvas.
- **What it gives:** `steps.<name>` holds each branch's steps' results, by branch and step - `steps.both.stock.low`
  above. Each step's own result is also read by its name after the parallel step, as a branch's are after an `if`:
  `steps.price`.
- **When a branch fails:** the step it failed at stops the others - each finishes the step it is on (nothing is cut
  off in the middle) and starts no other - and the parallel step fails with that first failure's error and place.
  The steps that ended are in the run's history. A step in a branch with `on_error: continue` goes on as anywhere
  else; a parallel step itself takes no `retry` or `on_error` (give them to the steps in its branches). A `stop` or
  a `where` that is not met ends its own branch only, as it ends a loop's item.
- **What a branch cannot hold:** a step that waits for a person, a call or a time (a form, an approval, a `wait`
  longer than an hour) - the run waits as a whole, so put it before or after the parallel step; and more that goes at
  once (another parallel step, a loop with `at_once`). A workflow that has one is refused when it is read. A `wait`
  of an hour or less is a pause within the run, and allowed. An AI agent in a branch whose tools ask a person first
  asks in the studio. A workflow a branch's step runs (`run_workflow`) does not wait either: its step that waits fails.

## Items at once: for_each with at_once

```yaml
- name: each
  for_each:
    items: "{{ value.orders }}"
    at_once: 4
    steps:
      - name: send
        http: { method: POST, url: "https://crm.example.com/orders", json: "{{ item }}" }
```

`at_once` (1 to 10; 1, one after another, when not given) lets that many items go at the same time, each starting
once one before it ends. The loop's result is each item's, in the items' order, as without it. When an item fails,
no other item starts, those going finish the step they are on, and the loop fails with the first failure. An item
that ends the loop (`stop`) lets no other start; the result holds the items before it. The same steps are refused
inside as in a parallel step's branches.

## Repeat until good: repeat

```yaml
- name: finished
  repeat:
    steps:
      - name: job
        http: { url: "https://jobs.example.com/{{ value.job }}" }
    until: "steps.job.body.status == 'done'"
    max: 10
    wait: 30s
    within: 10m
- name: report
  set: { ok: "steps.finished.met", report: "steps.finished.last.job.body.report" }
```

A **repeat** step runs its steps (a *try*), then works out `until` on what that try gave: true, and it is done;
otherwise it tries again - at most `max` times (1 to 20; 3 when not given). In the studio: *Repeat until good*, its
steps in a box on the canvas, as a loop's.

- **Inside a try:** `attempt` is which try it is (1, 2, ...), and `previous` what the try before gave, by step (null in
  the first) - to ask a model again with what was wrong last time, say. `until` reads the try's own steps as
  `steps.<name>`.
- **What it gives:** `met` (whether `until` held), `tries` (how many ran), `last` (what the last try gave, by step) and
  `results` (each try's, in order): `steps.finished.met`, `steps.finished.results[0].job`. It does not fail when its
  tries run out - an `if` on `met` after it chooses what then; a `where: steps.finished.met` stops the run there.
- **Time:** `wait` (at most an hour) is waited before each try after the first; with `within` (at most 3 hours), no try
  starts once that long has passed since the first began - nor a wait that would take it past it. A try going is not
  cut short. Every step of every try counts against the run's limits, and its `timeout`.
- **When a step fails:** the repeat fails with it, as a loop does - unless that step says `on_error: continue`, and
  `until` can read its `error`. A repeat step itself takes no `retry` or `on_error` (it tries again itself: raise its
  `max`).
- **What it cannot hold:** a step that waits for a person, a call or a time (a form, an approval, a `wait` longer than
  an hour): a repeat's tries go on within the run. A workflow that has one is refused when it is read. An AI agent in
  it whose tools ask a person first asks in the studio. To ask a person each time round - make, ask, change, ask
  again - use [rounds of changes](forms.md#rounds-of-changes), whose approval waits on the log each round.
- **A run cut short** goes on from the try that was going: the tries that had ended, and the steps of that try that
  had, are taken from the run's journal, and their waits are not waited again. Each step's record says which try it
  was (`place`: `finished:2`).

## Undo what was done: undo

```yaml
- name: hold
  http: { method: POST, url: "https://stock.example.com/holds", json: { sku: "{{ value.sku }}" } }
  undo:
    name: release
    http: { method: DELETE, url: "https://stock.example.com/holds/{{ steps.hold.body.id }}" }
- name: pay
  http: { method: POST, url: "https://pay.example.com/charges", json: { amount: "{{ value.amount }}" } }
  undo:
    - name: refund
      http: { method: POST, url: "https://pay.example.com/refunds", json: { charge: "{{ steps.pay.body.id }}" } }
    - name: tell
      email: { credential: mail, to: "{{ value.email }}", subject: Your order did not go through, text: Refunded. }
- name: ship
  http: { method: POST, url: "https://ship.example.com/orders", json: "{{ value }}" }
```

A step's `undo` - a step, or a list of up to 5 - runs when a **later** step makes the run fail. Each step that had
ended well and has one is undone in turn, **the last first**: above, when `ship` fails, `refund` and `tell` run,
then `release`. An undo's steps read the run as it was (`steps.pay.body.id`) and run one after another.

- **Each is recorded**, after the step that failed, with the step it undid (`undo_of`): the run's history shows what
  was undone, and how it went.
- **Best effort:** an undo step that fails is recorded with its error, and the next one is run all the same; the run's
  failure stays the step that failed. Its own `retry` tries it again first. Nothing undoes an undo: what an undo
  could not do is in the history, for a person to see to.
- **What is undone:** steps that ended well - not the step that failed, not one that failed and went on
  (`on_error: continue`), not one that did not run. A step in an `if` or a `switch` branch is undone if its branch
  ran. A run that ends well, or stops at a `where`, undoes nothing. A workflow a `run_workflow` step runs undoes its
  own steps when it fails; its steps are not undone when the run that ran it fails later - give the `run_workflow`
  step an undo for that.
- **Time:** undoing has 10 minutes of its own, after the run failed - even when it failed for taking too long; an
  undo step not started by then is not.
- **A run cut short while undoing** goes on undoing: the undo steps that had ended are taken from its journal, not
  run again, and its own steps are not taken up again. **Run again** of a run that undid steps runs it from the
  start.
- **What cannot have an undo, or be one:** a step in a loop, a repeat or a parallel step's branches (what ran there
  ran many times, or at the same time as others - give the loop, the repeat or the parallel step the undo); a step
  that waits for a person, a call or a time, or one that holds steps, as an undo step; an undo of an undo. A workflow
  that has one is refused when it is read. A `parallel` step's own undo undoes it as one step.
- **Where it is set:** `undo` is written in the workflow's file; a step's window in the studio has no setting for it.

## Switch a step off: off

`off: true` keeps a step in the workflow and passes it by in every run - a test, a preview and a real run alike -
as a branch not taken is: it makes no record, and a step after it that reads it reads nothing
(`{{ Coalesce(steps.<name>.field, ...) }}` gives such a step its own value). A step that holds steps (an `if`, a
loop, a repeat, a parallel step) is passed by with all it holds. The step is still checked as any step when the
workflow is read, so it is ready the moment it is switched on again: `off: false`, or no `off`. In the studio, the
switch beside a step's name in its window does the same, and the canvas shows the step faded.

## Limits, and what they count

- At most 10 steps go at the same time in one run: a branch or an item that goes at once holds nothing more that
  does. A run's branches and items are part of the run: `runs_at_once` still counts runs, and every step of every
  branch counts against the most steps one run takes, and its `timeout`.
- **A run cut short** - its node lost, its program stopped - goes on in each branch (or item) from the step that was
  going there: each branch's steps that had ended are taken from the run's journal, whatever order they were written
  in ([a run cut short](runs.md#a-run-cut-short-and-run-again)). Each step's request carries a key of its own, the
  branch or item part of it.
- **Its record:** each step's record says where it ran (`place`: `both:stock`, `each:3`); the history and the trace
  show the branches' steps under the parallel step, each with its own time.
