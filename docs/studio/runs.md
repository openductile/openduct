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
in), `run` (which run), `step` (the step it failed at), `error` (why), `error_kind`, `error_status` and
`may_send_twice` (what its request came to: [a write is never repeated blindly](#a-write-is-never-repeated-blindly)),
`at` and `original` (how the failed run started). The record still goes to CatchErr, to run again once the cause is
fixed.

- Only a workflow of the same workspace, started by **When one fails** with no workflow named, can be chosen; the
  studio refuses anything else when the workflow is saved.
- A failed run is sent on as it is kept, before its place is committed: a crash repeats it rather than lose it. If
  the workflow it goes to is a draft, the failures wait for it.
- A workflow that looks after failures and fails itself can send its own on; such a chain stops after 3.
- **When one fails** with a workflow named (*One workflow's*) still runs for every record that one workflow sets
  aside, without that workflow saying so. Its `trigger` has `workflow`, `run`, `error`, `error_kind` and
  `may_send_twice`.

### What an error never says

An error may quote what a service answered, and it goes to many places: `trigger.error` and the chat it is posted in, a
kept run, CatchErr, the log streams. The secrets the run was handed are taken out of it first, each shown as `•••`:

- the secret fields of every credential it used, a token fetched or renewed on the way, and what signed a request
  (`Authorization`, `X-Api-Key` and the like), also when it was typed into the step;
- as they are, and as an address, a form, JSON or Base64 writes them, or cut short.

An address OpenDuct names in an error is said without its query (`https://api.example.com/v1/items`). The host, the path,
the status and the service's own words stay. A credential's other fields (a user name, a region, the name of a key) stay
too.

- **A secret of fewer than 4 characters is not looked for.** It would be found in ordinary words. One that is an
  ordinary word or number is taken out wherever it stands: a long one of its own reads better, and is safer.
- **A step that ends well is not changed.** When a service gives a secret back in an answer that is no failure, the
  steps after may need it (a step that signs in), so it is passed on, and kept with the run's values.
- **A key typed into the body of a request is not known to be one.** Keep keys in
  [credentials](credentials.md).

## A write is never repeated blindly

Every request a step sends outside ends one of three ways, and a failed step says which:

| Kind (`error_kind`) | What happened | Examples |
|---|---|---|
| `not_sent` | The request never left whole: nothing can have been done with it. | The name did not resolve; the connection was refused or timed out; the TLS handshake failed; the address was refused before sending; the connection broke before the request's last byte left. |
| `answered` | The service answered, with its status (`error_status`), and said what became of it. | 400, 404, 409, 422, 429, 501, 503 |
| `may_have_arrived` | The request was sent whole and no answer settled it. The service may have done it, and the answer was lost on the way back. | No answer in time; the connection reset or closed after the request was sent; an answer cut off; 500, 502, 504, and any other 5xx not listed above |
| `failed` | The step failed with no request of its own to say why. | A formula that could not be worked out; a credential not connected |

Where 500 and 503 belong, by RFC 9110:

- **503 is answered.** It means the server could not handle the request (section 15.6.4): it was not done. It is
  tried again as before.
- **500 may have arrived.** It means an unexpected condition stopped the server from fulfilling the request
  (section 15.6.1), and it does not say how much was done before that. Section 9.2.2 says a client should not repeat
  a request that is not idempotent on its own unless it knows the request was never applied. A 5xx code that is not
  known is read as a 500 (section 15).
- **Other 5xx codes that say the request was not acted on are answered:** 501, 505, 506, 507, 510 and 511.

**Writes are not tried again after `may_have_arrived`.** `retry: {attempts, wait}` tries a step again as before,
except when its request changes something and may have arrived. A request changes something when its method is
`POST` or `PATCH`, or when an app's action is marked as a write. Such a step fails at once: its error ends with
*the request was sent and may have arrived, so it was not sent again*. A post whose answer was lost is not posted
twice. It is still tried again when one of these holds:

- **The request only reads, or doing it twice is the same as doing it once:** `GET`, `HEAD`, `OPTIONS`, `PUT` or
  `DELETE`, an app's action not marked as a write, or a model asked.
- **The app says its service honours the key OpenDuct sends.** Its definition names the header
  ([apps](../apps.md#a-service-that-honours-a-requests-key)). The step's request carries the same key on each try,
  so the service does it once. Only a step that sends a key counts. A step that says `idempotency_key: false` sends
  none, and a test run sends none.
- **The step says it may be sent twice:**

  ```yaml
  - name: notify
    retry: { attempts: 3, wait: 10s, after_may_have_arrived: true }
    http: { method: POST, url: https://hooks.example.com/notify, json: { text: "{{ value.text }}" } }
  ```

  In the studio, this is the step's *When it fails*, *Try again even if it may have arrived*. Use it only where a
  duplicate does no harm.

A request that was `not_sent`, and every `answered` one that a next try can mend (429, 503, a 404 for a record just
made), are tried again as before.

**Reading the kind.** A failed step's result, its record in the history and the run's record carry `error_kind`,
`error_status` (when it was answered) and `may_send_twice: true` when its request changes something, may have
arrived, and the step did not say it may be sent twice. A key the service honours does not clear it: a service keeps
a key only for a while (6 minutes at Xero, two hours at Zendesk, a day at Stripe), and a run is run again when a
person gets to it. With `on_error: continue`, the steps after it read them:

```yaml
- name: post
  on_error: continue
  http: { method: POST, url: https://social.example/api/posts, json: { text: "{{ value.text }}" } }
- name: lost
  if:
    when: '{{ steps.post.error_kind = "may_have_arrived" }}'
    then:
      - name: look
        stop: { error: "The post may be up already: look before posting it again" }
```

The run's page shows the kind beside a failed step's error: *not sent*, *answered 404*, or *sent - may have
arrived* with *running it again may send it twice*. A record set aside in CatchErr carries it in the headers
`openduct-error-kind` and `openduct-may-send-twice`. The workflow that `on_failure` names gets it as
`trigger.error_kind` and `trigger.may_send_twice`.

**Finding out instead of asking.** OpenDuct does not yet look the write up itself. A read cannot prove that a write
did *not* arrive: the service may not show it yet, or the request may still be in flight. So a read could only turn
*may have arrived* into *done*, and never into *safe to send again*. The services where duplicates hurt most give no
reference of the caller's own to look a post up by. Until then, the workflow chooses, as above.

## A run cut short, and Run again

A run keeps a journal of its steps as it goes: each step's record, as its history will show it, written to the
cluster as the step ends. When a run is cut short - its node lost, the program killed mid-run - it runs again on
whichever node takes its workflow up, and goes on from the step that was going: the steps that had ended are taken
from the journal as they were (their results, tries and time), not done again. That holds however the run started:
a webhook, a form, a topic, by hand or through the API, a scheduled time, Run again, a run going on from the answer
it waited for, and the steps of a workflow a `run_workflow` step ran.

**A stop.** A program told to stop (SIGTERM, Ctrl-C, a deploy) does not cut a step off: the step going ends, each
run stops before its next step, what it did written to its journal, and goes on from there at the next start - or on
the node its workflow's share went to. The stop waits for the steps going for 10 seconds at most; a step still going
then is cut off, and runs again as above. A caller waiting for a webhook's answer (a `respond` step) is answered
`202` with the run's id - its run is kept and goes on, so the delivery need not be sent again; a caller whose program
was killed gets no answer, and its run still goes on once.

**What is repeated, and what is not.**

- A step that had ended is not repeated: a request it sent, a message, a row written, a model asked.
- The step that was going when the run was cut short is run again. It may already have acted - a request sent
  whose answer never came back - so it can act twice. To let a service see the repeat for what it is, an `http` step
  that sends a `POST` or a `PATCH`, and an app's action, carry an `Idempotency-Key` header: the same each time that
  step of that run is tried (its tries under `retry`, a run cut short, Run again from its failed step), and a new one
  for each step, each loop item and each run. A service that takes such a key does the request once and gives the
  same answer again. A step that names its own `Idempotency-Key` header keeps it; `idempotency_key: false` sends none.
  A list read page after page, and a `GET`, carry none.
- Steps that only work something out (`set`, `if`, `switch`, `list`, ...) are written with the next step that acts
  outside: a crash can repeat those since the last one that did, which changes nothing outside.
- A run that waits (a form, an approval) keeps its steps with its wait, as before; a step that waits is not asked
  again once answered, and the steps after it are journaled like any other run's.
- An agent's step is taken whole from the journal once it has ended: the model is not asked again, nor its tools
  used. An agent cut off in the middle of its turns runs again whole: the model is asked again, and a tool's request
  carries the key it had.

**A workflow changed in between.** Each step's record carries a fingerprint of its settings. At the first step that
is not what the run had done - added, taken away, moved, or with settings changed - the rest of the journal is set
aside, and that step and every one after it run again. (A run that waits is stricter: one whose workflow changed
while it waited fails, saying so, as before.)

**Run again.** In a workflow's **CatchErr**, *Run all N again* (N, the records held) runs each record again from the step its run failed at:
the steps that had ended before it are taken from the run's history, as above, and the step that failed carries the
same key as when it failed. A service that keeps the answer it gave to a key gives the same answer again: to send
every request anew, use *Run all N again from the start* (in the API, `POST /api/workflows/<id>/failed/run` with
`{"from": "start"}`), which runs every step again with new keys. A run runs from its first step anyway when its
history kept no values (`keep_runs` with `steps`), when its steps are more than a journal holds (8 MB), and when it
had begun undoing its steps ([undo](flow-control.md#undo-what-was-done-undo)); a workflow a `run_workflow` step ran
runs again from its first step.

**Run again asks first when a write may have arrived.** A record whose failed step's request changes something and
may have arrived is marked in CatchErr: *running it again may send it twice*. Running such records again, from the
failed step or from the start, asks for confirmation first. Check the service, then confirm. In the API
(`POST /api/workflows/<id>/failed/run`), the request is refused with 409 and nothing is run unless it says
`{"confirm_may_send_twice": true}`. The list (`GET /api/workflows/<id>/failed`) gives each record's `error_kind` and
`may_send_twice`.

**Limits.** A run's journal holds at most 8 MB of step records; past it, its later steps are not kept, and a crash
repeats them. Once a run is in its history its journal is taken away (within a second or so); a journal is kept 24
hours at most. A journal that cannot be read whole - a gap, two nodes writing it - is not used: the run starts from
its first step, as it did before journals. In Keep nothing, each journal record is sealed with the studio's key and
bound to its run ([keep nothing](keep-nothing.md)); with no key, runs keep no journal, and a run cut short starts
from its first step (a stop then lets its runs finish, for 10 seconds at most).

A scheduled time is claimed before it runs, so it never runs twice: one cut short goes on from its journal, and one
whose journal cannot be used (none kept, or not read whole) is not run again. Not taken up again either: a workflow
tried in the editor (its **Run** goes while the page waits for it, and keeps no history), and alerts sent to a
messenger.

## Trying failed records again later

A service that is down for an hour outlasts any step's `retry:`. A workflow can have CatchErr try its failed records
again by itself, later, and hand a record to a person once its tries are spent:

```yaml
format: 2
name: Stripe payments to HubSpot
trigger: { stripe: { when: event, credential: stripe, events: invoice.paid } }
catcherr:
  run_again: { times: 3, first: 5m, most: 2h }   # 5, 10 and 20 minutes after each failure
  alert: { oldest_over: 30m }
steps:
  - name: customer
    hubspot: { action: upsert_contact, credential: hubspot, email: "{{ Lower(value.data.object.customer_email) }}" }
```

- **`run_again`:** how many tries (`times`, 1 to 20), the wait before the first (`first`, from 1s), each wait twice the
  one before, none longer than `most` (up to 7d). `run_again: true` is three tries, 5, 10 and 20 minutes on. Waits of
  your own are a list: `run_again: [5m, 15m, 1h]`. In the studio: the window of what starts the workflow, *Runs*,
  *Try failed records again later*. Off unless the workflow says.
- **A try is *Run again*:** it goes on from the step the run failed at, the steps that had ended taken as they were,
  and its requests carry the first run's keys - a service that honours them does the write once. Its run says which
  try it is: `trigger.catcherr` is `{ tries, since, of }`.
- **One try at a time, on one node.** In a cluster the node that reads the workflow's schedule queues each try when it
  is due and claims it before it runs, as it does a scheduled time: a try runs once, a restart or a node lost between
  two tries loses nothing (each record carries its schedule), and while runs are on hold no try starts - one that
  comes then waits for the hold to end.
- **A try that fails** sets the record aside again, a try more on its count. One that ends well leaves CatchErr.

## When a person must look

A record goes to a person - its state `review` - once its tries are spent, or at once when no try later can mend it.
The rule is the one a step's `retry:` uses, with what a wait of minutes cannot change:

| Tried again later | Straight to a person |
|---|---|
| 429, 408, 409, 423, 425 and every 5xx | 401 and 403, a credential not connected or whose sign-in ran out |
| A request that was not sent: a name that did not resolve, a connection refused or timed out | Any other 4xx: the service would answer the same |
| No answer in time, when sending again does no harm | A write that may have arrived ([never repeated blindly](#a-write-is-never-repeated-blindly)) |
| A run that took longer than its timeout | A failure in the workflow itself: a formula, a check, a stop |

Each record says where it stands: in the studio's CatchErr, *To be tried again in 8m - tried again 1 time* or *For a
person:* and why, with how long ago it first failed, and the workflow's page sums it up: *2 to be tried again, 1 for a
person, the oldest 2h 10m*. A person takes one record at a time - *Run this one again*, *From the start*, or *Mark
resolved* with a note of what was done - or all of them with *Run all again*. Each record taken leaves CatchErr and
is not tried again.

The workflow its `on_failure` names gets each failure with where its record stands: `trigger.state` (`held` or
`review`), `trigger.tries`, `trigger.next_try` and `trigger.why`. Send the urgent message only once a person must look:

```yaml
format: 2
name: Tell the team
trigger: failed
steps:
  - if:
      when: '{{ trigger.state = "review" }}'
      then:
        - name: tell
          slack: { action: send, credential: team-slack, channel: "#payments", text: "{{ trigger.name }} needs a person: {{ trigger.why }}" }
```

**Alerts by age, not by count.** One record stuck for hours matters more than ten that clear in a minute. With
`alert: { oldest_over: 30m }`, the dashboard alerts - and the workspace's alerts go out to its messengers - once a
record still to be tried has waited 30 minutes since it first failed, and again only once the oldest has waited four
times as long (2 hours). Records for a person always alert; records being tried, younger than that, are shown and not
sent. A workflow that says nothing of `catcherr` alerts as before, on any record waiting. The metrics give the same:
`openduct_catcherr_held{state}` and `openduct_catcherr_oldest_seconds{state}`, over the workflows the node keeps
([observability](../observability.md)).

**In the API.** `GET /api/workflows/<id>/failed` gives each record its `id`, `state`, `tries`, `next_try`, `why`,
`since` and `at`, and a `summary`. `POST /api/workflows/<id>/failed/<record>/run` (with `from` and
`confirm_may_send_twice`, as *Run all again*) runs one again; `POST /api/workflows/<id>/failed/<record>/resolve`
with `{"note": "..."}` (at most 1,000 characters) marks one resolved. A record already taken answers 404.

**How long records wait.** CatchErr keeps a record until it is tried, run again or resolved: the studio shows and
tries the newest 500, the runner the newest 10,000. A record keeps the steps its run had ended (up to 1 MB) so a try
goes on from where it failed after the history has let the run go. In Keep nothing no record is set aside, so nothing
is tried later: the run's outline says how it failed, and `on_failure` still gets it.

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
  by_hand: steps      # runs started by hand: POST .../run on a live workflow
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

## What a run was for

A run that ended well says the steps ran, not that the work was done. A workflow's `goal` says what each run should
achieve, with a number, and each run records whether it was met: see [a goal with a number](goals.md).

## When an answer changes shape

A service that renames a field fails nothing. The old name reads as null, and null moves on quietly: a fallback
picks another field, a write sends a blank, a sum leaves the row out. Every run is green, and the numbers are wrong
until someone adds them up.

So a workflow watches the fields its own text reads from each step's answer. The first run after a change says so:

```
Step `bank`: `body.amount` is not in its answer any more. It was there in every run since 2026-03-03. `total`
reads it. The run stopped before `write`.
```

**What is watched.** Each path a later field reads from `steps.<name>` - `steps.bank.body.amount`, or
`steps.bank.body.rows[].amount` for a field of a list's items - worked out when the workflow is read. A field
nothing reads never matters. A path a formula only asks about (`has()`, `type()`, a comparison with null) is never a
change: the formula already handles its absence. What a code step reads is not seen, and neither is an answer read
whole or by a key taken from the data.

**What is a change.**

- **Gone:** the path is absent or null, where every run so far - at least 5 of them - had it filled in. Under a
  list, a path is there when any item has it; a list with no items says nothing.
- **Kind changed:** a number is text now (`"1,234.00"`), or a record is a list, after 5 runs of the other kind.

These are not changes: anything in the first 5 runs, while the shape is being learned; and a path that was null or
absent in some run from the start, which was never always there.

**What then: `on_shape_change`**, at the top of the workflow, or on a step for that step's answer alone.

```yaml
name: Bank feed
on_shape_change: stop        # stop, note or off
steps:
  - name: bank
    http: { url: "https://bank.example.com/feed" }
    on_shape_change: note    # this step's answer only
```

- `stop`: the run fails at that step with the sentence above, before any step after it reads the answer. It goes
  where failed runs go: the `failed` trigger, the workflow `on_failure` names, the failed list.
- `note`: the run goes on. The step's record says what changed, and the run is marked `changed`.
- `off`: nothing is compared.
- Left out: `stop` when a step after it writes - an e-mail or a message, an HTTP request that is not a read, an
  app's action that writes, rows written to a table, SQL that is not a query - and `note` otherwise. For what started
  the run (`value.…` read by name), `note`.

**In the run's record.** The step has `shape_change`: `says` (the sentence), `then` (`stop` or `note`) and
`changes` - each with its `path`, `what` (`gone` or `kind`), what it `was` and is `now`, `since` when, the steps
that read it (`read_by`), and `beside`: the fields the answer has now at that place that nothing in the workflow
reads, which is where a renamed field shows. The run has `changed: true`. A run kept as an outline only - a workflow
that hides its values, an installation that keeps nothing - keeps `changed` and not the rest.

**Accepting a change.** A change is said on every run until the workflow is mended or the new shape is accepted.
Accepting forgets what was kept of that step's answer, and its shape is learned again from the next run.

```
$ openduct workflow shape bank-feed --studio https://flows.example.com
bank:
  body.amount  number  since 2026-03-03  (settled: a run that finds it gone says so)
$ openduct workflow shape bank-feed --studio https://flows.example.com --accept bank
```

The same over the API: `GET /api/workflows/<id>/shape`, and `POST /api/workflows/<id>/shape/accept` with
`{"step": "bank"}` (no step: every step's).

**What is kept.** For each path watched: how many runs had it (counted up to 5), whether any run found it missing,
its kind, and the day it was first seen. Names written in the workflow and their kinds: never a value, and never a
name taken from the data. It is kept where workflows' state is kept, in a record of its own: a workflow's own state -
what its `state` steps and scripts read and write - holds nothing of it. Once a path has settled, a run that finds
it as it was writes nothing. A test run and a preview compare with what is kept and keep nothing. An installation
that keeps nothing keeps no state, so there nothing is learned and nothing is compared.

Not yet: the studio's page for a change (**This is the new shape**, **Change what reads it**) and a filter for
changed runs; an answer's shape written beforehand (`expect:`); learning over more runs, or over a time, for a
workflow that runs every minute.
