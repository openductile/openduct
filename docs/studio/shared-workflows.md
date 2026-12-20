# Shared workflows: one contract for every caller

Some rules are needed in many places: which time and which person for a booking, a price, a route, whether a
customer may have something, a territory, a tax. Copied into each workflow that needs them, the copies drift apart -
and nothing fails, each keeps running with slightly different rules. Kept in one workflow that the others run, they
are said once.

A shared workflow says what it takes and what it answers in its **contract**. The contract holds for every way in:
another workflow's `run_workflow` step, a webhook the website calls, a form, a run started through the API, and an
AI assistant or agent calling it as a tool (MCP). So the same workflow can serve the other workflows, the website and
agents at once - and should it move to a service of its own one day, its callers send and get the same.

## The contract

```yaml
format: 2
name: Booking rules
trigger: webhook
contract:
  input:
    lead_id:  { type: string, required: true }
    service:  { type: string, required: true, choices: [consult, repair, install] }
    timezone: { type: string, required: true, format: timezone }     # an IANA name, checked
    earliest: { type: string, format: datetime }                       # an instant with its offset
  answer:
    slot_start: { type: string, format: datetime, required: true }
    timezone:   { type: string, required: true }
    assignee:   { type: string, required: true }
    reason:     { type: string, required: true }
  strict: true            # input fields it does not name are refused: true unless it says
steps:
  - ...
```

- **`input`**: each field the workflow takes, as a [tool's inputs](mcp.md#a-workflow-offered-as-a-tool) are written -
  its `type` (`string`, `number`, `integer`, `boolean`, `array`, `object`), whether it is `required`, the only values
  it takes (`choices`), a `description`, and for text a `format`:

  | `format` | What the text must be |
  |---|---|
  | `datetime` | an instant with its offset, as RFC 3339 writes it: `2026-12-14T09:30:00+01:00` |
  | `date` | a day: `2026-12-14` |
  | `timezone` | a time zone by its IANA name: `Europe/Berlin` |
  | `email` | an e-mail address |
  | `url` | an `http` or `https` address |
  | `uuid` | a UUID |

- **`strict`**: with `true` (the default), a field the input does not name is refused, so a caller that sends
  `tz` where the workflow reads `timezone` hears about it at once. `strict: false` lets such fields through and
  still checks the ones it names. Without `input`, the workflow takes whatever it is given.
- **`answer`**: the fields every answer has. The answer is what a caller gets: the body of the respond step that
  answered, or else the last step's result.
- A workflow without a contract works as it always has: nothing is checked, and its answers carry nothing more.
- A workflow [offered as a tool](mcp.md) takes its contract's input as its arguments: `tool:` then says its
  description and time, and the input is said once, in the contract.

## The input is checked before anything runs

Whichever way it is called, a run starts only on an input that fits. Every problem is said at once, in words a
person or a model can correct:

| Called by | An input that does not fit |
|---|---|
| A `run_workflow` step | the step fails, naming the workflow, every problem and the caller: `Booking rules does not take this input - timezone: it is needed (called by Lead intake at book)`; the caller's run goes to CatchErr |
| A webhook | `422` with `{"error": "...", "problems": ["tz: not a field this workflow takes (...)", "timezone: it is needed"]}` |
| A form | the form's page again, each problem beside its field |
| A run started through the API (`POST /api/workflows/<id>/run`) | `422`, as a webhook |
| An AI assistant or agent (MCP) | the call answered as an error it can read and correct, as for any tool |

## An empty answer is not a success

A run that ends well without the answer its contract says **fails**, at its last step, with what is missing -
`answer missing slot_start`, or `answer missing assignee: it is blank` for a required text left blank - and goes to
CatchErr like any failed run. The website is never told "confirmed: (blank)".

When a workflow has, rightly, nothing to give in some cases, it says so with **outcomes**: each a name, with the
fields its answer has. Every answer then names its outcome in `outcome`, and a caller branches on that, never on blank
fields:

```yaml
format: 2
name: Booking rules
trigger: webhook
contract:
  input:
    lead_id:  { type: string, required: true }
    service:  { type: string, required: true, choices: [consult, repair, install] }
    timezone: { type: string, required: true, format: timezone }
  answer:
    reason: { type: string, required: true }          # every answer has it
  outcomes:
    booked:
      slot_start: { type: string, format: datetime, required: true }
      assignee:   { type: string, required: true }
    no_slot: {}                                       # nothing more than the reason
steps:
  - name: free
    http: { url: "https://calendar.example.com/first-free?service={{ value.service }}&timezone={{ value.timezone }}" }
  - name: found
    if:
      when: "{{ IsBlank(steps.free.body.start) }}"
      then:
        - name: none
          respond:
            body: { outcome: no_slot, reason: "No {{ value.service }} slot free in the next two weeks" }
      else:
        - name: booked
          respond:
            body:
              outcome: booked
              slot_start: "{{ steps.free.body.start }}"
              assignee: "{{ steps.free.body.person }}"
              reason: "The first free {{ value.service }} slot"
```

An answer whose `outcome` is missing or not one of them fails the run too.

## Every answer says which rules gave it

The answer of a workflow with a contract says which workflow gave it, which **version** of it, and which run - so
"why did this lead go to Sam?" is answered by the rules of the time, and a caller can keep them with the decision.
Each save of a workflow is a new version.

- **A `run_workflow` step** gives, beside `status`, `result` and `steps`: `answer` (as a webhook or an assistant gets
  it), `workflow` (`{id, name}`) and `version`. The run is the caller's own.
- **A webhook's answer** carries the headers `openduct-workflow` (its id), `openduct-version` and `openduct-run`.
- **An MCP tool's result** carries `_meta: {workflow: {id, name}, version, run}`.

## A retry does not decide twice

A caller that tries again - after a timeout, a restart, a second click - must not book a second slot. A
`run_workflow` step's **`key`** names the request:

```yaml
- name: book
  run_workflow:
    workflow: booking-rules
    input: '{{ { lead_id: value.lead_id, service: value.service, timezone: value.timezone } }}'
    key: "{{ value.lead_id }}"
    for: 24h            # how long its answer is kept: 24h unless it says, at most 7d
```

- A second call with the **same key and the same input** gets the first answer, with `again: true`, and the shared
  workflow does not run again. Its steps are not kept: `steps` is empty on the second call.
- The **same key with another input** is refused: the first answer stands, and a new request takes a new key.
- Only a digest of the key and of the input is kept, beside the answer, for `for`. Two calls at the very same moment
  may both run: a key holds a retry, not a race.
- A key keeps values between runs, so an installation that [keeps nothing](keep-nothing.md) refuses it.

Over a webhook, the trigger's [`idempotency`](triggers.md#repeats-taken-as-one) does the same with the caller's
`Idempotency-Key` header.

## Who calls it, and what a change would break

- **In the studio**, a workflow's *Uses* view lists under *Used by* the workflows whose `run_workflow` steps run it,
  each with its steps and what of their calls the contract would break. While the workflow has changes not yet
  saved, the draft's contract is checked, so a change that breaks a caller is seen before it is saved. The API:
  `GET /api/workflows/<id>/callers` (the saved contract), or `POST` with `{"definition": ...}` (a draft's).
- **On the command line**, `openduct workflow check booking-rules.yaml --workflows-dir workflows/` checks the
  folder's calls to the file, and the file's calls to the folder's workflows that have contracts, and fails when one
  would break, naming the caller and its step:

  ```text
  1 call(s) would break:
    - Lead intake (lead-intake.yaml), step book: it does not give `timezone`
  ```

  `openduct workflow test` shows a sample event the contract refuses, with its problems, in place of its run.

What can be told before a run is what a caller writes into its step: the fields of an input written as a record
(`'{{ { lead_id: value.lead_id, service: "repair" } }}'`, or as an expression in a file without `format: 2`) - a
required field it does not give, a field the workflow does not take, a value written as it is (`"repair"`) that is not
of its type, format or choices. A value a formula works out, and an input that is a formula's whole value (`'{{ value
}}'`, or none: the caller's own value), are checked when the call runs.

## One workflow for workflows, the website and agents

The booking rules above, with a webhook and a tool, serve all three under one contract:

```yaml
format: 2
name: Booking rules
trigger: webhook                  # the website's booking page calls it, and shows the answer
tool:                             # AI assistants and agents call it over MCP
  description: Find the first free slot for a lead, and who takes it.
contract:
  input:
    lead_id:  { type: string, required: true }
    service:  { type: string, required: true, choices: [consult, repair, install] }
    timezone: { type: string, required: true, format: timezone }
  answer:
    reason: { type: string, required: true }
  outcomes:
    booked:
      slot_start: { type: string, format: datetime, required: true }
      assignee:   { type: string, required: true }
    no_slot: {}
steps:
  - name: free
    http: { url: "https://calendar.example.com/first-free?service={{ value.service }}&timezone={{ value.timezone }}" }
  - name: found
    if:
      when: "{{ IsBlank(steps.free.body.start) }}"
      then:
        - name: none
          respond: { body: { outcome: no_slot, reason: "Nothing free in the next two weeks" } }
      else:
        - name: booked
          respond:
            body:
              outcome: booked
              slot_start: "{{ steps.free.body.start }}"
              assignee: "{{ steps.free.body.person }}"
              reason: "The first free slot"
```

And each lead workflow runs it by its id in the studio (by its name in a folder of files; a push puts the id in):

```yaml
- name: book
  run_workflow:
    workflow: booking-rules
    input: '{{ { lead_id: value.id, service: value.service, timezone: value.timezone } }}'
    key: "{{ value.id }}"
- name: tell
  if:
    when: '{{ steps.book.answer.outcome = "booked" }}'
    then:
      - name: confirm
        set:
          text: '{{ "Booked for " & steps.book.answer.slot_start & " with " & steps.book.answer.assignee }}'
```

- A lead workflow that stops sending `timezone` fails at its `book` step, named, instead of booking in the wrong zone;
  `workflow check` and the *Used by* list say so before it is saved.
- The website gets `422` with the problems for a bad request, and the slot with the version that chose it otherwise.
- An agent reads the tool's input schema from the contract, and the answer's `_meta` says which version answered.

See also: [flow control](flow-control.md), [triggers](triggers.md#answering-the-caller), [MCP](mcp.md).
