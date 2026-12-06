# AI agents

An **AI agent** step is a model that, in each run, works towards a goal over several turns: each turn it calls one
or more of its tools, or answers. What a tool gives back goes to the model for its next turn.

```yaml
- name: assistant
  agent:
    credential: model                  # an ai credential, as Ask AI's
    instructions: You answer the shop's customers. Look an order up before you say anything about it.
    input: '{{ value.message }}'       # the goal of this run
    tools:
      - name: order_status
        description: An order's status, by its id.
        parameters:                    # the JSON schema of the arguments the model fills
          type: object
          properties: { id: { type: string } }
          required: [id]
        http: { url: 'https://shop.example.com/api/orders/{{ args.id }}', credential: shop }
    allow: [order_status]              # optional: the only tools that may run
    memory: { key: '{{ value.chat_id }}', window: 10, clear: '{{ value.message = "/start" }}' }
    output: { schema: { type: object, properties: { answer: { type: string } }, required: [answer] } }
    max_turns: 10
```

- **The model**: the credential's (or `model`), asked as Ask AI asks it - so any model Ask AI reaches, in either API
  shape. `temperature` is optional; a model that refuses it is asked again without it. `fallback` names other models
  asked in order when it fails for its own reasons (busy, down, unreachable, a refusal), as Ask AI's does ([AI
  steps](../ai-steps.md#a-fallback-model)); the one that answers keeps the turns after, and the record's `fallback`
  says when and why each took over.
- **Guard**: `guard: {mask: personal, refuse: {words: [wire transfer]}, refusal: Please ask the shop's staff.}` checks
  the input before the model reads it - masked, or refused and answered without the model - and the answer before
  it is given ([guards](../ai-steps.md#guard-a-text)).
- **In a chat**: a chat trigger whose `stream` names the agent (or whose last step it is) shows each turn's words
  as the model writes them, its tool calls put together from their pieces in either API shape; the chat ends with
  the agent's answer ([chat](chat.md)).
- **Files**: `files: '{{ value.photo }}'` (a file or a list) gives the run's pictures, audio and documents to the
  model with the input, on every turn, in the form its service takes ([AI steps](../ai-steps.md#files-pictures-audio-video-and-documents));
  the transcript lists them by name, type and size.
- **Tools.** Each is a name (letters, digits, `_` and `-`), a description the model chooses it by, the JSON schema of
  its arguments, and one step it runs: an HTTP request (with this machine's network kept out of reach, as for the
  HTTP step), JavaScript or Python (sandboxed, as the code steps are), another workflow of the workspace
  (`run_workflow`: the arguments are its input unless it names one), an app's action (the inputs the step does not
  give are the model's to fill, and the schema is made from them), another agent (it takes its task as
  `args.input`), or any other step that answers - not those that shape a run (filter, branch, switch, loop, wait,
  stop, respond). A tool reads the model's arguments as `args`, beside `value`, `steps` and `trigger`. The arguments
  are checked against the schema before the tool runs; a mismatch, a failure or a refusal goes back to the model,
  which may try again. At most 32 tools; agents use other agents as tools at most 3 deep.
- **A place to think.** `- think` among the tools gives the model a tool that only takes its reasoning down: what it
  knows, what the rules ask, what the tools gave back, what to do next. It changes and fetches nothing; the model is
  told the thought was noted, and the thought stays in the step's record with the other calls. Name it otherwise, or
  describe it your way, with `- {think: true, name: plan, description: ...}`. It helps most where a step needs care
  between calls: a refund policy to check, several tools' answers to weigh.
- **An MCP server's tools.** `- mcp_server: {url, credential}` gives the agent every tool the server offers, listed
  when the run starts: each with the server's description and schema, called on one session for the step's turns
  (signed in with a bearer, header or basic credential; this machine's network out of reach, as for the MCP step).
  `include: [names]` keeps only those, `exclude: [names]` leaves those out - a name the server does not offer stops
  the step, saying so. A tool name a model does not take (`files.read`) is offered as one it does (`files_read`) and
  called by its own. A preview calls only the tools the server marks as only reading (or all, with `read_only:
  true`); a test run lists nothing. With its servers' tools an agent has at most 128 tools, each name once.

  ```yaml
  tools:
    - think
    - mcp_server:
        url: https://tools.example.com/mcp
        credential: tools-token
        exclude: [delete_all]
  allow: [files_read, search]          # a server's tools may be named here too
  ```
- **What may run.** `allow` names the tools that may run: the others are not offered to the model, and a call to one
  is refused. (A person's approval before a tool that changes data runs is still to come.) The arguments come from
  the model, which the message it is given can steer: take them as you would a webhook's input, and give a tool that
  changes data only what it needs.
- **Limits.** `max_turns` (10 by default, at most 50); `max_tool_calls` (20, at most 100 - after the last, the
  model is told to answer with what it has; and at most 32 in one turn); `timeout`, the step's time (5m, at most
  30m: a call still going then is cut off); `max_tokens`, one answer's (1,024: the model is asked not to think first, so the limit is the answer's); `max_total_tokens`, the whole step's
  (200,000). `max_turns`, `max_tool_calls` and `max_total_tokens` may be formulas (`'{{ steps.limits.tokens }}'`),
  worked out as the step starts - a run's own budget, such as one a caller asks for - and checked as fixed ones are.
- **Memory**, off unless asked. The conversation is kept under the key the step names - a chat's id, a customer's -
  and its last `window` turns (a message and its answer: 10 by default, at most 50) go back to the model in the next
  run with that key. `clear`, a formula (`{{ value.message = "/start" }}`), forgets it and starts afresh when it is true; a conversation is
  forgotten `forget_after` its last turn (30d by default, from 1m to 365d). Memories are kept on the broker, in the
  compacted topic `__openduct.memory` - durable, and the same on every node of a cluster - under the workspace, the
  workflow and the step, so no other workspace, workflow or step reads them. A turn is kept
  whole: the message, the tools the agent called to answer it with what each gave back, and the answer - so the next
  run sees what an earlier answer was based on, and does not look the same thing up again. A message and an answer are
  cut to 8,000 characters, a tool's result to 2,000. Two runs of the same conversation at once each keep their
  own turn, the later one winning: a chat's messages in order (one at a time, or keyed) keep them all. An installation
  keeps at most 100,000 conversations, every workspace's together; past that, a new one lets go of the one nearest to
  being forgotten.
- **Memory kept elsewhere.** `store` keeps the conversations in a store of the workflow's own, with the same window,
  clear rule, time to forget and keys (`w.<workspace>.<workflow>/<step>/<key>`):
  `store: postgres, credential: app-db, table: agent_memory, create: true` - one row a conversation (`key`, `turns`
  as JSON, `forget_at`; the table made with an index on `forget_at` when `create` says), rows past their time not
  read and a few deleted on each write; `store: redis, credential: cache` - the key `openduct:memory:<key>`, its TTL
  the time to forget; `store: mongodb, credential: shop-mongo, collection: support.agent_memory, create: true` - one
  document a conversation (`_id` the key, `turns`, `forget_at`; `create` makes a time-to-live index on `forget_at`, so
  MongoDB deletes those past their time, and none past it is read); `store: table, table: agent_memory` - a data
  table with the columns `key` (text), `turns` (JSON) and `forget_at` (date and time), which the studio offers to
  make, a row holding at most 64 KiB (the oldest turns let go to fit). A test run reads nothing and keeps nothing; a
  preview reads, and keeps nothing.
- **The memory step** (`memory`, *Agent memory*) reads, adds to or clears an agent's conversation on purpose,
  outside the agent's run. It names an agent step of the workflow that has memory and reaches that memory as the
  agent does - its store, its key formula (or the step's own `key`), its window and time to forget:

  ```yaml
  - name: earlier
    memory: { agent: helper, read: 5 }        # the last 5 turns; read: true - all that is kept
  - name: note
    memory: { agent: helper, add: { message: "{{ value.question }}", answer: "{{ steps.reply.text }}" } }
  - name: forget
    memory: { agent: helper, key: "{{ value.chat_id }}", clear: true }   # or clear: 2 - the last two turns
  ```

  `read` gives `turns` (each `{message, answer, tools}`, the tools the agent called to answer it), `messages` (as an
  AI step's `messages` takes them) and `count`; `add` keeps one turn as the agent keeps its own (the last `window`
  turns, the oldest let go) and gives `count`; `clear` gives `removed` and `count`. A count is 1 to 100. A test run
  reads nothing and keeps nothing; a preview reads, and shows what it would keep.
- **The answer** is text, or with `output: json` any JSON, or with `output: {schema: ...}` JSON matching a schema -
  checked, with one more turn to put a wrong answer right, and the step failing, saying why, if it is still wrong.
  The JSON is `steps.<name>.json`, the text `steps.<name>.text`.
- **Its record**: the answer, the `usage` of all its turns, every `turn` (its time, tokens and the tools it called)
  and every `call` (the tool, its arguments, its result cut short, its time, its error), and the conversation as a
  `transcript`; the studio shows each call. A **test** sends nothing: it shows the first request it would send and
  answers as a real run would, saying so, and starts with no memory. A **preview** asks the model for real, runs the
  tools that read, shows those that write without sending them, reads the memory and keeps nothing.
- **Schemas** are read for `type`, `enum`, `const`, `properties`, `required`, `additionalProperties`, `items`,
  `anyOf`, `minimum`, `maximum`, `minLength`, `maxLength`, `minItems` and `maxItems`; `description`, `title`,
  `default`, `examples`, `format` and `pattern` go to the model but are not checked.
