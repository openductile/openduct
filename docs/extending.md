# Adding your own apps and your own functions

OpenDuct comes with apps and with functions for expressions. When the one you need is not there, you add it. This
page shows how, with examples that were run before they were written down (a laptop, 10 December 2026, made-up
shop data, and a small stand-in "stock service" on the same machine).

- [Adding an app](#adding-an-app)
- [Adding a function](#adding-a-function)
- [What is not there yet](#what-is-not-there-yet)

## Adding an app

An app is a description of a service: where it is, how to sign in, and the actions it offers. It is a text file,
not a program. There are three ways to add one.

| You have | Do this | Who can use the app |
|---|---|---|
| The service's API description (OpenAPI or Swagger), or its MCP server | **Apps → Add an app** in the studio | That workspace |
| The same, and you want the app as files you keep in Git | `openduct app from-openapi` or `openduct app from-mcp` | Every workspace, with `--apps-dir` |
| Only the service's documentation | `openduct app new`, then describe its actions by hand | Every workspace, with `--apps-dir` |

### In the studio, from an API description

Open **Apps** and press **Add an app**. Give the address of the service's API description, upload the file, give
an MCP server's address, or paste an `app.yaml`.

![The Apps page with "Add an app" open: an address, a file, an MCP server or an app.yaml; under it, the app made from the stock service's description](images/extending/apps-add.png)

**The example.** This description of the stand-in stock service was uploaded, as a file of 15 lines:

```json
{
  "openapi": "3.0.3",
  "info": { "title": "Stock service", "version": "1.0.0", "description": "How many of an item are left." },
  "servers": [{ "url": "http://127.0.0.1:15499" }],
  "paths": { "/stock/{sku}": { "get": {
    "operationId": "getStock",
    "summary": "How many of an item are in stock",
    "parameters": [{ "name": "sku", "in": "path", "required": true,
                     "schema": { "type": "string" }, "description": "The item's code" }],
    "responses": { "200": { "description": "The count", "content": { "application/json": { "schema": {
      "type": "object", "properties": { "sku": { "type": "string" }, "in_stock": { "type": "integer" } } } } } } }
  } } },
  "components": { "securitySchemes": { "token": { "type": "http", "scheme": "bearer" } } },
  "security": [{ "token": [] }]
}
```

**What OpenDuct made of it**: an app called `stock_service` with one action, `get_stock`, one input (`sku`), an
output of `sku` and `in_stock`, and a sign-in that sends an access token. It also wrote a README and recorded
tests: one of the action, one of a refusal. This is the definition it wrote:

```yaml
# Stock service: made by `openduct app from-openapi` from a description uploaded (Stock service 1.0.0, OpenAPI 3.0).
# Checked as made. Change what you like, then run `openduct app check` and `openduct app test` again.
format: 2
app: stock_service
name: "Stock service"
category: other
description: "How many of an item are left."
hosts: ["127.0.0.1"]
base_url: "http://127.0.0.1:15499"
sign_in:
  - id: stock_service
    label: "An access token"
    fields: [{ name: token, label: "The access token (or API key) it sends as a bearer token", secret: true }]
    headers: { Authorization: "Bearer {{ credential.token }}" }
actions:
  get_stock:
    label: "How many of an item are in stock"
    method: GET
    path: "/stock/{{ input.sku }}"
    inputs: [{ name: sku, label: "The item's code", required: true }]
    output: { sku: text, in_stock: number }
```

Two things it said on the way:

- A description that does not say how the service signs in is refused, with the reason: *the description does not
  say how it signs in*. Add the sign-in to the description (as above), or choose one when asked.
- It scored the app 75 out of 100, under the bar of 80 that an app shipped with OpenDuct must reach. It said why:
  the action has no description, and there is no link to the vendor's API reference. A custom app may be saved
  under the bar; the report is there so you know what is thin.

**Using it.** The app's step is offered in that workspace's workflows like any other. Add a credential for it
under **Credentials**, then the step:

```yaml
- name: stock
  stock_service: { action: get_stock, credential: stock-key, sku: '{{ value.sku }}' }
- name: answer
  set:
    sku: '{{ value.sku }}'
    left: '{{ steps.stock.in_stock }}'
    enough: '{{ steps.stock.in_stock >= value.qty }}'
```

Given `{"sku": "TOTE", "qty": 2}`, the step asked the stock service and gave `{"sku": "TOTE", "in_stock": 7}`, and
the workflow answered `{"sku": "TOTE", "left": 7, "enough": true}`.

![The new app's step in a workflow: its credential, its one input, and the answer that came back](images/extending/app-step.png)

Good to know:

- A custom app belongs to its workspace. No other workspace sees it or can use its credentials.
- It may only reach the hosts its definition names. An address on your own network needs
  `--allow-private-network`, as for any step.
- It can be exported as `app.yaml`, changed and removed on the same page.
- A custom app has no triggers yet, and cannot sign in at the vendor's own page (OAuth's authorization code).
  Those need an app the installation adds, below.

### As files, for every workspace

The same generator runs from the command line and writes a folder you keep in Git:

```sh
openduct app from-openapi https://vendor.example/openapi.json --name vendor   # or a file: ./openapi.yaml
openduct app from-mcp https://mcp.vendor.example/mcp --name vendor_mcp --token-file mcp-token.env
openduct app new my_crm                    # an empty one, to describe by hand
openduct app check apps/vendor --bar 80    # every name, host and expression checked
openduct app test apps/vendor              # its recorded tests, with no account and no network
openduct start --apps-dir apps             # the apps in that folder, in every workspace
openduct workflow test flow.yaml --apps-dir apps   # a workflow that uses them, answered from their recordings
```

Everything an app can say - actions, lists that go through pages, sign-ins, triggers, recorded tests - is in
[apps](apps.md), and [the tutorial](tutorials/build-an-app.md) builds a real one step by step.

## Adding a function

The functions an expression can use are listed in [expressions](expressions.md). When you need one that is not
there, there are three ways to get it, from the lightest to the heaviest.

| You need | Do this |
|---|---|
| A calculation that expressions cannot write | A **Code** step (JavaScript or Python) |
| A package from PyPI or npm (an SDK, a parser, a date library) | A Code step on this machine's Python or Node.js ([code steps](studio/code-steps.md)) |
| The same calculation in many workflows | Put the Code step in a small workflow, and call it with **Run a workflow** |
| A new function inside expressions themselves, for everyone | Add it to OpenDuct's source and build it |

### A Code step

A Code step is given the record (`value`) and what earlier steps gave (`steps`), and returns a value. It reaches
nothing outside: no files, no network. This one works out a shipping cost:

```yaml
- name: cost
  javascript: |
    const base = { CA: 9, US: 12 }[value.country] ?? 25;
    const extra = Math.max(0, Math.ceil(value.weight_kg) - 1) * 2.5;
    return { cost: base + extra, free: false, zone: base === 25 ? 'international' : 'domestic' };
```

Given `{"weight_kg": 2.4, "country": "CA"}` it gave `{"cost": 14, "free": false, "zone": "domestic"}`.

![A Code step: the input on the left, the code in the middle, what it returned on the right](images/extending/function-step.png)

Both languages are built in: JavaScript runs on [Boa](https://boajs.dev) inside `openduct`, and Python on
[RustPython](https://rustpython.github.io) in `openduct-python`, which ships beside it. Neither needs Node.js or
CPython on the machine. `openduct workflow test <file>` runs a workflow on its sample, step by step, sending nothing.

- **What a step is given:** `value` (the event), `steps` (each earlier step's result, by name), `trigger`, and in a
  loop `item` and `index`. JavaScript `return`s its answer; Python sets `result`. `console.log` and `print` are kept
  as the step's logs, beside its input and output in the studio.
- **Limits:** 10 seconds unless the step sets `timeout` (up to 60 s); 256 KiB of code; a 4 MiB answer; 1 GiB of
  memory; 64 KiB of logs. An installation may give each script another amount of memory, and run only so many at
  once (`--script-memory-mib`, `--scripts-at-once`:
  [unattended setup](studio/unattended-setup.md#scripts-and-schedules)).
- **A sandbox:** each script runs in a process of its own, with no environment, no files and no network. On Linux the
  process also gives up, before the script starts, file access (Landlock, from Linux 5.13) and TCP connections (from
  Linux 6.7); an older kernel keeps the rest of the sandbox. JavaScript is the language
  alone: no `fetch`, timers, `require` or files. Python has the computing part of its standard library (`json`, `re`,
  `datetime`, `math`, `decimal`, `statistics`, `collections`, `itertools`, `hashlib`, `base64`, `csv` and more) and
  none of the modules that open a socket or start a process. A script cannot reach OpenDuct's data, keys or
  credentials: it computes an answer from what it is given.
- **Packages from pip or npm:** a step with `runtime: python` or `runtime: node` runs on the machine's own Python or
  Node.js instead, with the packages it names at exact versions (at most 50), installed when the workflow is saved,
  and the network open to them. Such a step has 30 seconds unless it says (10 minutes at most) and 1 GiB of memory
  (16 GiB at most), and runs only where it can be kept from OpenDuct's files - Linux with Landlock - unless the admin
  starts OpenDuct with `--allow-unconfined-code-steps` ([code steps](studio/code-steps.md)). For a long-running service of your own (a model kept in memory, say), run
  it with any Kafka client: it reads a topic and writes its results to another, and OpenDuct carries both as Kafka
  would ([connecting](guide/connecting.md)).
- **Pipelines** (topic to topic) use [CEL expressions](expressions.md).

Two [templates](../templates) start from code: `code-score-a-lead.yaml` (Python) and `code-dedupe-contacts.yaml`
(JavaScript).

### A function of your own, used everywhere

Put that step in a workflow of its own - here "Work out shipping" - and any workflow in the workspace can call it
as a step. That is a function: one place to change it, one name to call it by.

```yaml
- name: ship
  run_workflow:
    workflow: <the id of "Work out shipping">
    input: '{{ { weight_kg: value.weight_kg, country: value.country } }}'
- name: quote
  set:
    order: '{{ value.order }}'
    shipping: '{{ steps.ship.result.cost }}'
    total: '{{ value.subtotal + steps.ship.result.cost }}'
    zone: '{{ steps.ship.result.zone }}'
```

| The order | The quote |
|---|---|
| `{"order": "A-1042", "subtotal": 51, "weight_kg": 2.4, "country": "CA"}` | `{"order": "A-1042", "shipping": 14, "total": 65, "zone": "domestic"}` |
| `{"order": "A-1050", "subtotal": 20, "weight_kg": 0.4, "country": "FR"}` | `{"order": "A-1050", "shipping": 25, "total": 45, "zone": "international"}` |

![The Run a workflow step calling "Work out shipping": its input as a formula, and the result that came back](images/extending/function-call.png)

The input is one formula that makes the record the called workflow starts with. Its answer is read as
`steps.<name>.result`.

### A new function in expressions, for developers

Expressions are run by one runner that an engine plugs into. CEL is the engine that is built in. Adding a function
to it is a change to OpenDuct's source, in Rust:

1. Write the function in `crates/openduct-expr/src/functions.rs`, beside the others, with its limits: how long a
   text or a list it takes, and what it answers for a value that is missing.
2. Add its tests there, and a line for it in [expressions](expressions.md) with an example that was run.
3. For it to be used in `{{ }}` formulas too, give it its formula name in `crates/openduct-expr/src/formula/`
   (`to_cel.rs`, and `helpers.rs` for one CEL lacks): a name the reader does not know is refused. The
   [formula guide](formula-guide.md) lists them.
4. `cargo xtask check`, then open a pull request.

A whole other language can be plugged in the same way: it implements the `Language` trait of `openduct-expr`
(a name, and a `compile` that reads and checks an expression), registers itself when the program starts, and a
workflow or a pipeline then names it with `language:`. Everything else - the steps, the run history, the audit
log, traces and lineage - is the runner's and stays the same whichever engine works an expression out.

## What is not there yet

| Not there yet | What there is today |
|---|---|
| A function you add to expressions without building OpenDuct | A Code step, a workflow you call, or a change to the source |
| Triggers in a custom app made in the studio | Triggers in apps the installation adds with `--apps-dir` |
| Signing in at the vendor's page (OAuth) from a custom app | A key, a token, a user name and password, or a client ID and secret |
| A workflow run by another workflow using its workspace's custom apps | Use the custom app's step in the calling workflow |
