# Workflows as files, with an AI coding assistant

A workflow is a YAML file, so it can be written in an editor - by a person, or by an AI coding assistant working in
the same folder - then checked, tried on sample records and pushed to the studio from the command line. This page
covers the starter folder, the schema an editor checks a file against, the reference both read, and how a file
reaches the studio as a draft, never live.

## A starter folder

```sh
openduct init orders
```

writes three files, and refuses - writing nothing - when any of them is there already:

| File | What it is |
|---|---|
| `orders/AGENTS.md` | How workflows are written here, for an AI coding assistant that reads `AGENTS.md` (and for a person): the file format, formulas only between `{{` and `}}`, where the schema and the reference come from, and the loop below. |
| `orders/workflow.schema.json` | The JSON Schema of a workflow file ([below](#the-schema-in-the-editor)). |
| `orders/workflows/large-orders.yaml` | An example: started by hand (`trigger: manual`), a `sample` record, a filter, a `set` step, and two kept cases. |

The loop AGENTS.md describes, on the example:

```sh
$ cd orders
$ openduct workflow check workflows/large-orders.yaml
workflow Large orders (large-orders): 2 steps, ready
2 kept case(s): run them with openduct workflow test --cases
$ openduct workflow test workflows/large-orders.yaml --cases
case           result  what differed
a-large-order  passed
a-small-order  passed
2 of 2 cases passed.
```

`openduct workflow test workflows/large-orders.yaml` runs it once on its `sample`, sending nothing, and prints the
run step by step as JSON: here the note `Order 1001 from Ann comes to 250`. The workflows go to the studio with
`openduct workflow push workflows --draft` ([below](#pushing-drafts)). The schema stays beside `workflows/`, not in
it, because a push sends every workflow file of the folder.

## The schema, in the editor

```sh
openduct schema workflow --out workflow.schema.json
```

writes the JSON Schema (draft-07) of a workflow file. The program makes it from what its own workflow reader takes
and from the apps' definitions, so it matches the version that wrote it: write it again after an upgrade. A YAML
file names it on its first line - the comment the YAML language server reads:

```yaml
# yaml-language-server: $schema=../workflow.schema.json
format: 2
name: Large orders
```

An editor with that language server then checks the file while it is written and offers what may come next:

- the file's settings (`name`, `format`, `trigger`, `steps`, `sample`, `cases`, `on`, ...), each with a description;
- the triggers, and an app's own triggers with their `when` and settings;
- the kinds of step - exactly one in a step - and what every step may say beside it (`name`, `retry`, `on_error`,
  `undo`, `off`), at every depth: inside `if`, `for_each`, `repeat`, `parallel`, `switch`, `classify` and
  `sentiment`;
- for an app's step, its `action`, its `credential`, and that action's inputs: the ones it needs, and no others;
- for a model's step (`embed`, `transcribe`, `make_image`, `speak`), its settings; `ai` takes a schema of its own
  and is left open.

The settings of the other built-in steps are left open: `openduct workflow check` reads them, and says what is wrong
and where. The schema describes every app's actions, so it is a few megabytes, on one line. `--apps-dir <dir>`
adds apps of your own (`<dir>/<id>/app.yaml`). Every template OpenDuct carries is checked against it in its tests.
A validator that copies each referenced definition into the place that names it - Ajv does unless told
`inlineRefs: false` - runs out of stack on a schema this size; with that option it reads it in about two seconds.

## The reference

`openduct reference` prints what a workflow file may say, from public sources only: the workflow reader's own lists
and the documentation pages they name, the apps' definitions (`apps/<id>/app.yaml`), and real steps from the
templates the program carries.

| Command | What it prints |
|---|---|
| `openduct reference` | The file's settings, how formulas are written, the triggers, the kinds of step, and what every step may say. |
| `openduct reference steps` | Each kind of step: its page here, the settings the templates give it (most used first), and the smallest real example. |
| `openduct reference triggers` | The same for each trigger. |
| `openduct reference <kind>` | One kind of step or trigger, as `openduct reference for_each` or `openduct reference schedule`. |
| `openduct reference apps` | Every app: id, name, category, what it does. |
| `openduct app show <app>` | One app, from its definition: each action with its inputs (kind, needed or not) and what it gives, whether it changes anything, the credentials it signs in with and their fields, its triggers, a step to start from and a step from a template. `openduct reference <app>` prints the same. |

Each takes `--json` for JSON in place of text.

## Pushing drafts

```sh
export OPENDUCT_TOKEN=odapi_...      # an API token with the editor role
openduct workflow push workflows --draft --studio https://flows.example.com
```

saves the folder's workflows in the studio as drafts: a new one is made switched off; one that is off gets a new
version and stays off. A workflow that is live is refused, because a workflow runs its newest version and the change
would run at once; so is a file that says `on: true`. When one file is refused, nothing is saved. Nothing is turned
on, off or deleted: a person looks at the draft in the studio and turns it on there. API tokens, their roles and
their workflow scopes are those of [CI/CD](cicd.md).
