# MCP: tools for AI assistants, and from them

MCP (the Model Context Protocol) is how AI assistants find and call tools. OpenDuct speaks it both ways: each
workspace is an MCP server that offers its workflows as tools, and the **MCP tool** step calls a tool of any MCP
server. For writing workflow files with an AI coding assistant, `openduct mcp` is a server of another kind, on the
assistant's machine: see [the building MCP server](../building-mcp.md).

## A workflow offered as a tool

In a workflow's *Starts when* window, **Offer it as a tool to AI assistants**: say what it does, in words a model
reads to choose it, and the arguments it takes. In the file it is `tool:` beside the trigger:

```yaml
format: 2
name: Price an item
trigger: manual
tool:
  description: The price of an item from the price list, for a quantity.
  input:
    sku: { type: string, description: "The item's code", required: true }
    qty: integer                   # just the type, when that says enough
  timeout: 30s                     # how long a call waits for the answer: 60s unless it says, at most 5m
steps:
  - ...
```

- Its **name** is the workflow's made one word (`price_an_item`) unless `name:` gives one: letters, digits, `_`, `-`
  and `.`. Two workflows with the same tool name: the older one is offered, and the Settings page says why the other
  is not.
- An input's **type** is `string`, `number`, `integer`, `boolean`, `array` or `object`; it may be `required`, say what
  it is (`description`) and list the only values it takes (`choices`).
- A call's arguments are checked against the inputs before anything runs: a missing, unknown or mistyped one is
  answered as an error the assistant can read and correct.
- A workflow with a **contract** (what it takes and answers, for every way in: see
  [shared workflows](shared-workflows.md)) takes the contract's input as its arguments, and its result carries
  `_meta: {workflow, version, run}`.
- A call **runs the workflow** with the arguments as `value` (`trigger.trigger` is `tool`, `trigger.tool` the tool,
  `trigger.token` the token's name), as any other run: it is in the workflow's history, and a failed one goes to
  CatchErr. Its **answer** is what the run ended with: its respond step's body if it has one, else its last step's
  result (a record is also sent as structured content). A failed run answers with where and why it failed.
- Only a **live** workflow is offered. One started by a topic or by another workflow's failure reads its
  events from there, so it cannot be a tool; a webhook or schedule workflow can be one too.

## The workspace's MCP server

*Settings → Tools for AI assistants (MCP)* shows its **address** - `https://<the studio>/mcp/<workspace id>` - the
workflows it offers, and its **tokens**. An assistant signs in with a token a workspace admin makes there:

- sent as `Authorization: Bearer odmcp_...`; shown once when made, kept only as its SHA-256;
- limited to every tool or the ones chosen, and to so many requests a minute (60 unless it says, up to 1,000);
- revoked with a click (on every node of a cluster within a few seconds).

Its limits: each token's requests a minute, counted on each node (`429` with `Retry-After` past it); 16 calls
running at once in a workspace on each node; a call waits up to the tool's timeout - the run goes on past it and its
history shows how it ends; an answer of at most 1 MiB and a request of at most 1 MiB; ten wrong tokens in a minute
make their address wait the minute out. A request from a page of another site (its `Origin` not one of the studio's names) is refused, so a
name pointed at this machine reaches no workspace's tools. Like a webhook, the address is reached by whatever name
the assistant knows (behind a proxy, the proxy's).

It speaks MCP's Streamable HTTP transport, version `2026-07-28` (each request carrying its version, nothing kept
between requests) and, for assistants that have not moved on, `2025-11-25`, `2025-06-18` and `2025-03-26` (after
their `initialize`, with no session). It offers tools only - no resources, prompts or notifications - and signs in
with its own tokens, not MCP's OAuth flow.

## The workflows themselves, for an assistant

A token offers the workflows' tools and nothing else, unless the admin who makes it chooses more under
**Workflows**:

| The token's choice | What the assistant also gets |
|---|---|
| *only as tools* (the default) | nothing more |
| *see and try* (`"workflows": "read"`) | the five tools below that read |
| *see, try and run* (`"workflows": "run"`) | those, and `openduct_run_workflow` |

| Tool | What it does |
|---|---|
| `openduct_list_workflows` | The workflows: each one's id, name, what starts it, whether it is on, its version. |
| `openduct_get_workflow` | One workflow's definition, as its file has it. |
| `openduct_test_workflow` | A test run on an input (its sample when none): every step's result, **nothing sent**. |
| `openduct_list_runs` | Its latest runs, newest first (10 unless `limit` says, at most 50), without their steps' results. |
| `openduct_get_run` | One of its latest 50 runs, every step with its result and error. |
| `openduct_run_workflow` | Runs one that is **on**, for real, on an input; waits up to a minute and gives the run, or its id to read later. |

What holds for every one of them:

- **Only what the token reaches.** A token made for chosen tools sees and runs those workflows only; one made for
  every tool reaches every workflow of the workspace, offered as a tool or not. Another workspace's are never
  reached. A workflow it does not reach reads the same as one that is not there.
- **Nothing is changed.** No tool makes, changes, turns on, turns off or deletes a workflow, and none reads or
  writes a credential. A test run's credentials are masked, as in the studio.
- **A workflow that hides its runs' values** (`hide_values`) is not tried here, and its runs are given without
  their values, as the studio shows them.
- **A policy** that refuses one of a workflow's steps refuses its test run and its run, with the reason.
- **A run made this way** is a run like any other: in the history with `trigger.tool` (`openduct_run_workflow`)
  and `trigger.token` (the token's name), counted in the token's requests a minute and the workspace's calls at
  once; not started while runs are on hold.
- `openduct_get_workflow` gives the definition as written. A key someone typed into a step instead of a credential
  is in it: the [security report](security-report.md) finds those.

A workflow offered as a tool under one of these names keeps its name: the workspace's own tool of that name is then
not listed.

## The MCP tool step

```yaml
- name: weather
  mcp:
    url: https://tools.example.com/mcp
    credential: weather-token      # bearer, header or basic; none for a server that asks for none
    tool: get_forecast
    arguments: { city: '{{ value.city }}', days: 3 }
    timeout: 30s                   # each request: 30s unless it says, at most 5m
    read_only: true                # the tool only reads: a preview calls it
    fail_on_error: true            # false: a tool's error is its result instead of failing the step
```

- Its result: `answer` (the tool's structured answer, else its text read as JSON, else its text), `text`, `content`
  (every item, images and links included), `is_error`, and `protocol` (the version spoken). Without `tool:`, the
  step lists the server's tools instead: `tools` (each with `name`, `title`, `description`, `input_schema`) and
  `count`.
- In the builder, **list its tools** asks the server, with the step's credential, and each argument of the chosen
  tool gets its own field.
- It speaks `2026-07-28` first and, with a server that answers as an earlier version would, that version's
  handshake (and its session, ended when the step is done); what each server spoke is remembered for an hour.
- It is an HTTP request like any other: not to this machine's own network unless allowed; a test sends nothing and
  shows the call it would make; a preview lists tools for real but only shows a call, unless `read_only` says the tool
  only reads.

## For an agent step

An agent's tools can be an MCP server's: `- mcp_server: {url, credential}` among its tools gives it every tool the
server offers (or those `include` names, or all but those `exclude` names), listed when the run starts and called on
one session for the step's turns ([AI agents](ai-agents.md)). Underneath, `openduct_flow::mcp::Session` lists them
(`tools`, each with the name, description and JSON Schema a model's tool definition takes) and calls the one the
model picks (`call`), through the run's effects. A workflow offered as a tool is `Workflow::tool`: `input_schema()` for the model, `check()` for the
arguments it sends. See the module's documentation.
