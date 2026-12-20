# OpenDuct, step by step, in pictures

Every example on this page was run before it was written down. Each shows the input it was given and the
output it gave, and each picture is the real studio on a laptop on 10 December 2026, with made-up shop data.

- [Working things out: formulas](#working-things-out-formulas)
- [Doing something for each item: loops](#doing-something-for-each-item-loops)
- [Reusing a workflow inside another](#reusing-a-workflow-inside-another)
- [More than one way in: several triggers](#more-than-one-way-in-several-triggers)
- [When something goes wrong](#when-something-goes-wrong)
- [Seeing what happened](#seeing-what-happened)
- [Who can do what](#who-can-do-what)
- [Adding your own apps and functions](extending.md)
- [What is not there yet](#what-is-not-there-yet)

## Working things out: formulas

A step says what it needs with formulas, written between `{{` and `}}`. `value` is the event that started the run.
`steps.<name>` is what an earlier step gave. A formula never loops forever and never touches files or the network.
The [formula guide](formula-guide.md) has every function, and what catches people out.

**The input** (an order):

```json
{
  "order": "A-1042",
  "customer": { "name": "  sam lee ", "country": "CA" },
  "lines": [
    { "sku": "TOTE", "qty": 2, "price": 19.5 },
    { "sku": "MUG",  "qty": 1, "price": 12.0 }
  ]
}
```

**The step** (Set fields), and what each formula gave:

| Field | Formula | Result |
|---|---|---|
| `order` | `{{ value.order }}` | `"A-1042"` |
| `customer` | `{{ Trim(value.customer.name) }}` | `"sam lee"` |
| `items` | `{{ Sum(value.lines, qty) }}` | `3` |
| `total` | `{{ Round(Sum(value.lines, qty * price), 2) }}` | `51` |
| `tax` | `{{ Round(Sum(value.lines, qty * price) * 0.05, 2) }}` | `2.55` |
| `ships_free` | `{{ Sum(value.lines, qty * price) >= 50 }}` | `true` |
| `region` | `{{ If(value.customer.country in ["CA", "US"], "North America", "Elsewhere") }}` | `"North America"` |

In the studio the step's window shows all three side by side: what the step can read on the left (click a field to
put it in the box you are writing in), the formulas in the middle, and the output on the right after **Preview**.

![A Set fields step: the input on the left, seven formulas in the middle, the output on the right](images/tour/expressions.png)

**A field that is not there** is blank, however deep it is. Given an order with no amount,
`{{ IsBlank(value.amount) }}` gave `true`, and so did `{{ IsBlank(value.customer.phone) }}` when there was no
customer at all. A check for an amount that is missing or not positive is
`{{ Or(IsBlank(value.amount), value.amount <= 0) }}`.

## Doing something for each item: loops

There are two ways to go through a list, and they are for different jobs.

**Inside one formula**, when you only need to work something out. No loop step is needed:

| What you want | Formula | Result on the order above |
|---|---|---|
| One value from each item | `{{ ForAll(value.lines, sku) }}` | `["TOTE", "MUG"]` |
| Only some items | `{{ Filter(value.lines, qty > 1) }}` | the TOTE line |
| A total | `{{ Sum(value.lines, qty * price) }}` | `51` |
| Is it true for every item? | `{{ CountIf(value.lines, qty > 0) = CountRows(value.lines) }}` | `true` |

**With a Loop step**, when each item needs steps of its own: a lookup, a message, a row written. The loop runs its
steps once for each item. Inside it, `item` is this time's item and `index` its place in the list. After it, the
loop's result is a list with what each round gave. With *Items at once* (`at_once`), several items go at the same time
([flow control](studio/flow-control.md#items-at-once-for_each-with-at_once)).

This workflow takes an order and, for each line, asks another workflow whether there is enough stock. Then it works
out whether the whole order is ready.

**The input:**

```json
{ "order": "A-1042", "customer": "Sam Lee",
  "lines": [ { "sku": "TOTE", "qty": 2 }, { "sku": "MUG", "qty": 1 }, { "sku": "LAMP", "qty": 3 } ] }
```

**What happened**, from the preview: the loop ran three times (TOTE in stock, MUG short by 1, LAMP in stock); the
next step gave `{"order": "A-1042", "lines": 3, "short": ["MUG"], "ready": false}`; the order took the back-order
branch; and the answer was `{"order": "A-1042", "ready": false, "short": ["MUG"]}`.

![The canvas after a preview: the loop in its dashed box with the step it repeats, then the summary, the branch that was taken, and the reply](images/tour/loop-canvas.png)

The loop step itself needs one thing: the list to go through.

![The loop step: "for each item of {{ value.lines }}"; inside, the item is `item` and its place is `index`](images/tour/loop-step.png)

A loop stops by itself when the list ends. There is no "while" that could run forever.

## Reusing a workflow inside another

A workflow can run another workflow as one of its steps and use what it gives back. Build a small one once - check
stock, check an address, price a basket - and call it from anywhere in the workspace.

**The small workflow**, "Check stock for an item". Given `{"sku": "MUG", "qty": 2}` it answered
`{"sku": "MUG", "wanted": 2, "in_stock": false, "short_by": 2}`.

![The called workflow on the canvas: started by hand or by another workflow, one step of code](images/tour/subflow-canvas.png)

**The step that calls it**, inside the loop above. You choose the workflow and say what its input is - here `{{ item }}`,
the order line of this round. The output shows the called workflow's own result and each of its steps.

![The Run a workflow step: which workflow, its input, and the result that came back](images/tour/subflow-step.png)

Good to know:

- The result is read as `steps.<name>.result` - above, `steps.stock.result.in_stock`.
- The called workflow runs as part of this run. If it waits for a form or an approval, this run waits with it, at
  this step.
- An AI agent can be given a workflow as one of its tools ([agents](studio/ai-agents.md)).

## More than one way in: several triggers

Orders come from the shop's webhook and from a form someone fills in after a phone call. One workflow takes both:
it names each trigger, and each run says which one started it in `trigger.name`. A Switch gives each one's fields
the same shape; the steps after it are shared.

```yaml
format: 2
name: Orders, from the shop and by phone
triggers:
  - name: shop
    webhook: { token: made-up-token }
    sample: { order: "A-1042", email: "sam@example.com", total: 51 }
  - name: phone
    form:
      title: An order taken by phone
      fields:
        - { name: who, label: Customer e-mail, type: email, required: true }
        - { name: amount, label: Total, type: number, required: true }
    sample: { who: "kim@example.com", amount: 18.5 }
steps:
  - name: shaped
    switch:
      cases:
        - label: shop
          when: '{{ trigger.name = "shop" }}'
          steps:
            - name: from_shop
              set: { order: "{{ value.order }}", email: "{{ value.email }}", total: "{{ value.total }}" }
      default:
        - name: by_phone
          set: { order: '{{ "P-" & Upper(Left(Substitute(uuid(), "-", ""), 6)) }}', email: "{{ value.who }}", total: "{{ value.amount }}" }
  - name: order
    merge: { of: ["{{ steps.from_shop }}", "{{ steps.by_phone }}"], mode: choose }
  - name: noted
    set: { order: "{{ steps.order.order }}", total: "{{ steps.order.total }}", came_by: "{{ trigger.name }}" }
```

`openduct workflow test` tried each trigger on its own sample, sending nothing (`--trigger phone` tries one):

| Trigger | What `noted` gave |
|---|---|
| `shop` | `{"order": "A-1042", "total": 51, "came_by": "shop"}` |
| `phone` | `{"order": "P-44DBCF", "total": 18.5, "came_by": "phone"}` |

Good to know:

- Each webhook and form has its own address - `/hooks/<hook>/shop`, `/forms/<hook>/phone` - with its own token or
  sign-in; each schedule keeps its own times, and each app's poll what it has seen.
- On the canvas the triggers stand side by side above the steps; *Add another trigger* in the trigger's window adds
  one, and *Start from*, beside Preview and Run, picks the one to try.
- Combinations that would start two runs for one thing - two triggers reading the same topic, two *By hand* (a workflow has one Run button) - are
  refused when the workflow is saved, saying which and what to do ([several triggers](studio/triggers.md#several-triggers-on-one-workflow)).

## When something goes wrong

Things fail: a service is down for a moment, a card is declined, an order arrives with a field missing. OpenDuct
gives each of these its own answer, and never throws the record away.

**The choices, at a glance.** Every step has the first three under *When it fails*; the rest are steps and
triggers of their own.

| You want | Set | In a workflow file |
|---|---|---|
| Try the step again (not when its credential is not connected, or the service refused the key or the access: a next try cannot mend those; not a write that may have arrived, unless a repeat is safe: [a write is never repeated blindly](studio/runs.md#a-write-is-never-repeated-blindly)) | *Tries* and *Wait between* | `retry: { attempts: 3, wait: 1s }` |
| Stop the run and keep the record to run again (the default) | *Then: stop - to CatchErr* | `on_error: stop` |
| Carry on with the next step | *Then: carry on* | `on_error: continue` |
| Catch the error and do something else | carry on, then a Branch on the step's error | `when: "{{ Not(IsBlank(steps.<name>.error)) }}"` |
| Refuse bad input yourself | a Stop step with a reason | `stop: { error: "..." }` |
| Undo what earlier steps did, when a later one fails | the workflow's file (no setting in the studio) | `undo: [...]` ([undo](studio/flow-control.md#undo-what-was-done-undo)) |
| Try until the result is good | a Repeat until good step | `repeat: { steps: [...], until: ... }` ([repeat](studio/flow-control.md#repeat-until-good-repeat)) |
| React to any failed run | a workflow started by a failure | `trigger: { failed: { workflow: ... } }` |
| Tell people | the workspace's alerts | Settings |

One workflow, "Take a payment", shows them. Three orders were sent to it.

![The payment workflow after a preview: a check, the charge, a step that failed and was passed over, the receipt, the reply](images/tour/errors-canvas.png)

**1. Try again.** A step can be tried several times with a wait between. Here the charge is tried 3 times, 1 second
apart. A step added in the studio that reaches outside starts with three tries by itself.

![A step's "When it fails" settings: tries, the wait between, and then stop and send to CatchErr, or carry on](images/tour/errors-step.png)

**2. Carry on.** A step that does not matter enough to stop the run can be set to carry on. Order A-1042 was paid
even though the loyalty service could not be reached: that one step is marked failed, the rest ran, and the answer
was `{"paid": true, "reference": "PAY-A-1042"}`.

**3. Catch it.** After a step that carries on, the next steps can ask whether it failed: its result has an
`error`. This was run with a service that does not exist:

```yaml
- name: loyalty
  on_error: continue
  retry: { attempts: 2, wait: 1s }
  http: { url: "https://loyalty.example.invalid/points/A-1042", timeout: 5s }
- name: caught
  if:
    when: "{{ Not(IsBlank(steps.loyalty.error)) }}"
    then:
      - name: note
        set: { problem: "{{ steps.loyalty.error }}", points: "{{ 0 }}" }
    else:
      - name: fine
        set: { points: "{{ 10 }}" }
```

The step was tried twice and failed, the branch took `then`, `note` kept the reason
(`error sending request ... dns error ...`), and the run went on to its end as **done**.

**4. Stop with your own reason.** A Stop step ends the run, and can fail it with words of your own. Order A-1044
came with no amount, and its run failed with: *The order A-1044 has no amount to charge*.

**5. Nothing is lost: CatchErr.** Order A-1043's card was declined on all three tries. Its run failed - and its
record is kept, with the reason, in the workflow's **CatchErr**. Fix the cause, press **Run again**, and it goes
on from the step it failed at: the steps that had ended are not done twice (**from the start** runs them all again).

![CatchErr: each record whose run failed, with the reason, and a button to run them all again](images/tour/catcherr.png)

**6. See exactly where it failed.** A failed run is opened like any other: each step, what it was given, what it
answered, and the step that failed in red.

![A failed run opened: the check took the "then" branch, and the stop step failed the run with its reason](images/tour/failed-run.png)

**7. Do something when a run fails.** A workflow can be started by another workflow's failure. This one starts
whenever "Take a payment" fails, with the failed record as its input and the reason in `trigger.error`. It ran once
for each failed order.

![A workflow whose trigger is "another workflow's run fails"](images/tour/failed-trigger-canvas.png)

**8. Tell someone.** A workspace's admin chooses where failed runs are told: Slack, Microsoft Teams, Google Chat,
Discord, Telegram or WhatsApp. A run that should have started and did not is an alert as well.

**And if the machine itself stops** halfway through a run, the event is still on disk. When OpenDuct comes back,
the run goes on from the step that was going: the steps that had ended are not done again
([runs](studio/runs.md#a-run-cut-short-and-run-again)). An event is never skipped.

## Seeing what happened

**Every run, step by step.** How long each step took, how many times it was tried, what it was given and what it
gave. For an AI step: the words sent to the model, its answer, the model's name and the tokens used.

**Every version.** Each time a workflow is saved, the version is kept: when, and whether it came from the studio,
a push from the command line, a promotion from another environment, a rollback or Git. Any version can be opened
again, named with a note, set beside another to see what changed, or restored as the newest
([versions](studio/organising.md#versions-named-side-by-side-restored)).

**The workflow as a document.** A button beside Save lays the workflow out as a page - what starts it, each step in
the order it runs, its settings, kept cases and notes - to save as a PDF and hand on.

![The Versions tab: each saved version, when, where it came from, and how many steps it had](images/tour/versions.png)

**Every change, and who made it.** The audit log writes down each change in a workspace: who made it (a person, or
an API token and whose it is), what it was, to what, when, from where, and how it was answered - a refused attempt
too. A secret is never in an entry, and nothing can edit or remove one. A workspace's admins read their own.

![The audit log: when, who, what, to what, the result and the address](images/tour/audit.png)

Type a word to narrow it. Here, everything that was turned on or off, and by whom - a person, or the API token
"CI deploy":

![The audit log searched for "turned": only the entries of workflows turned on or off](images/tour/audit-search.png)

Sign-ins are kept apart, for the installation's admin. A wrong password is written down as refused:

![The audit log's sign-ins: each sign-in, and one that was refused](images/tour/audit-signins.png)

**The log, in an open format.** OpenDuct's own log is shown in the studio and kept on disk as OpenTelemetry log
records (OTLP JSON Lines, a file a day). An OpenTelemetry Collector can read those files and send them to any
backend. This is one real line, shortened:

```json
{"resourceLogs":[{"resource":{"attributes":[{"key":"service.name","value":{"stringValue":"openduct"}},
 {"key":"service.version","value":{"stringValue":"0.3.0"}}]},
 "scopeLogs":[{"scope":{"name":"openduct_studio::manager"},
 "logRecords":[{"severityText":"INFO","body":{"stringValue":"workflow running"}}]}]}]}
```

![The Logs page: each line with its time, level and where it came from, searchable](images/tour/logs.png)

**Each run as a trace.** Every run is also kept as an OpenTelemetry trace: a span for the run and one for each
step, with when it started, how long it took, how many times it was tried and whether it failed. If the request
that started the run carried a trace (a W3C `traceparent` header), the run goes on in that trace; and each HTTP
step hands the trace on to the service it calls. So one trace can show the caller, the workflow, and what the
workflow called. A span holds names, times and counts - never the data. This is one real span, of a step that
called a stock service inside a loop:

```json
{"traceId":"4bf92f3577b34da6a3ce929d0e0e4736","spanId":"ae50e67908570180","parentSpanId":"e80ff128569eec76","name":"stock","kind":3,
 "startTimeUnixNano":"1796060862287215000","endTimeUnixNano":"1796060862290722000",
 "attributes":[{"key":"openduct.step.kind","value":{"stringValue":"http"}},
  {"key":"openduct.step.attempts","value":{"intValue":"1"}},
  {"key":"http.response.status_code","value":{"intValue":"200"}}],
 "status":{"code":1}}
```

The stock service received `traceparent: 00-4bf92f3577b34da6a3ce929d0e0e4736-ae50e67908570180-01` with that
call: the same trace, and this step's span. The run in the studio shows the trace's id:

![A run opened in the studio: done, how long it took, and the id of its trace](images/tour/trace-run.png)

The files are in the log's folder, under `traces`; an OpenTelemetry Collector reads them and sends them to any
tracing backend ([traces](observability.md#traces)).

**Where data came from and went: lineage.** Each run also says, in the OpenLineage format, which data sets it read
and which it wrote. Two workflows were run here: "Take an order" takes an order over a webhook and writes it to the
`orders` topic; "Ship an order" starts for each message of `orders` and writes to `shipments`. These are the real
events, shortened to what matters (`w.01a2…657e.` is the workspace, as the broker names its topics):

| Event | When (UTC) | Job | Read | Wrote |
|---|---|---|---|---|
| `START` | 18:10:58.628 | Take an order | - | `topics/w.01a2…657e.orders` |
| `COMPLETE` | 18:10:58.654 | Take an order | - | `topics/w.01a2…657e.orders` |
| `START` | 18:11:05.654 | Ship an order | `topics/w.01a2…657e.orders` | `topics/w.01a2…657e.shipments` |
| `COMPLETE` | 18:11:05.671 | Ship an order | `topics/w.01a2…657e.orders` | `topics/w.01a2…657e.shipments` |

The first workflow's output and the second's input are the same name: that is what a lineage tool joins them by,
to draw order → orders → shipments. An event holds names only, never an order. Today the lineage covers topics and
data tables; the tables a SQL step touches, files and pipelines are not in it yet
([lineage](observability.md#lineage)).

**Numbers for your monitoring.** Started with `--metrics-listen`, OpenDuct serves metrics in the Prometheus text
format: requests and how long they took, bytes in and out, connections, failed sign-ins, how far behind each
consumer is. Any Prometheus-compatible scraper reads them, an OpenTelemetry Collector included
([metrics](observability.md#metrics)).

## Who can do what

A workspace holds its own workflows, credentials, files and runs. Its members are **Admin**, **Editor** (builds and
runs) or **Viewer** (looks). A workspace's admins rename it from its menu in the side; the installation's admin makes
and deletes workspaces (never the last one, nor one with a live workflow). Programs sign in with API tokens that have a role, an expiry, and can be revoked with a
click.

![The Members page: each person and their role](images/tour/members.png)

![Settings, at Tools for AI (MCP): the address AI assistants use to reach the workspace's workflows as tools, and their tokens](images/tour/settings.png)

## What is not there yet

Said plainly, so nobody has to find out the hard way:

| Not there yet | What there is today |
|---|---|
| Lineage for SQL steps, files and pipelines | Lineage for topics and data tables, in the OpenLineage format |
| Traces and lineage sent straight to a backend | Files on disk in the open formats, which a collector reads and sends on |

The whole list of what OpenDuct does and does not do is in [capabilities](capabilities.md).
