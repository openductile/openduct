# The chat

A workflow whose trigger is **Chat** has a chat at `/chat/<hook>` - a random address, as a webhook's is. Each message
is a run, and the run's answer goes back to the chat.

In an installation that keeps nothing, a conversation's earlier turns are held in memory only - forgotten 30 minutes
after its last message, and at a restart - and the chat page says so ([Keep nothing](keep-nothing.md)).

```yaml
format: 2
trigger:
  chat:
    texts: { title: Help desk, welcome: "Hi! Ask me about your order.", placeholder: Your question }
    theme: { accent: "#0f766e", background: "#ffffff", text: "#1f2933" }
    origins: ["https://www.example.com"]   # the sites that may show it and send it messages
    # password: a-password-of-your-own     # none unless set; with one, the page asks for it
    history: 10                            # earlier turns each run is given (0 to 50)
    limits: { message: 4000, per_session: 20, per_address: 60 }
    wait: 2m                               # how long the chat waits for an answer (1s to 5m)
    stream: answer                         # the AI or agent step shown as it is written (default: the last step, if one)
steps:
  - name: answer
    ai:
      credential: model
      system: You answer our customers kindly, in a few sentences.
      messages: '{{ value.history }}'
      prompt: '{{ value.message }}'
```

**Where the chat is** (the trigger's window shows each, ready to copy):

- **Its page**: `https://<studio>/chat/<hook>`, made by the studio from the trigger's words and colours, with no script,
  style or font from anywhere else.
- **On a site**, as a chat button: `<script src="https://<studio>/chat/<hook>/embed.js" async></script>`
  (`data-open="true"` opens it at once, `data-side="left"` puts it on the left, `data-name` and `data-email` say who
  the person is); or in a frame: `<iframe src="https://<studio>/chat/<hook>">`. The site must be in `origins`.
- **From a front end of your own**: `POST /chat/<hook>/messages` with `{"message": "...", "session": "...",
  "person": {...}}`. The answer is `{"answer", "session", "run"}` (and `data`, a respond step's whole body, and
  `messages`, what the run said on the way), or, with `accept: text/event-stream`, events: `start`, `message` for
  what the run says on the way, `text` as the answer is written (`reset` when its step starts again), then `answer`
  - or `error`.

**What a run is given**: `value.message` (what the person wrote), `value.session` (the conversation's id, the same for
every message of it), `value.history` (its earlier messages, oldest first, as an AI step's `messages` takes them:
`[{role, content}]`), and `value.person` (what the site or the front end said about the person, or `{}`). `trigger` is
`{trigger: "chat", session, at, reply}`. Messages of one conversation run one after another, in order.

**The session is the conversation's key.** The page makes a random one and keeps it in the browser; a front end
sends its own (16 to 128 letters, digits, `-`, `_`, `.`, `:` - unguessable, since whoever has it continues the
conversation), or is given one in the first answer. An AI agent's memory keys a conversation by it.

**The answer** is the run's last respond step's body (its `text`, `answer` or `message`, or the body itself when it
is text), or else the last step's `text`, `answer`, `message`, `output` or `reply` - an AI step's `text`. A run that
is filtered out answers nothing; one that fails shows the trigger's error words, never the error.

**As it is written**: the AI step named by `stream` asks its model for its answer as events and the chat shows each
piece as it comes; the respond step's (or last step's) answer replaces it when the run is done. An agent step streams
each of its turns: what the model writes in a turn is shown as it comes, its tool calls are put together from their
pieces and run, and the next turn starts the shown answer again - so the chat ends with the agent's last words. An
agent with a [guard](../ai-steps.md#guard-a-text) is not streamed: its answer is shown once it is checked. This is so when the
run is on the node the chat's message reached - always, on one node; in a cluster, a run on another node answers
whole when it is done.

**Earlier messages**: each node reads the workflow's history of runs (kept 14 days) as it is written, so a
conversation goes on whichever node its next message reaches, and across a restart. A node remembers a
conversation for a day after its last turn - its last 50 turns, within 48 KB (each message and answer kept to 8,000
characters) - read back from the last 1,000 runs when it starts.

**Protection**:

- No cookie is read or set: a site cannot act for anyone through a visitor's browser. A message from a browser must
  come from the chat's own page or a site in `origins`, as JSON; any other site is refused (and is not let read an
  answer).
- **Password** (optional): the page asks for it; a front end sends it as `authorization: Bearer <password>`, as
  `x-openduct-token`, or as `password` in the body. Ten wrong ones in a minute make an address wait a minute.
- **Limits**: messages a minute per conversation (`per_session`, 20) and per address (`per_address`, 60; 0 for none -
  behind a proxy every message comes from the proxy's address); a message of at most `limits.message` characters
  (4,000; at most 16,000) and 16 KB; a request of at most 64 KB; at most 512 messages of one chat waiting for their
  answers on a node. Limits are counted on each node.
- The page shows every word as text, never as HTML, and only the studio and the sites in `origins` may frame it.
- What a person writes, and what the site says about them, is a run's input: it is kept in the workflow's history
  of runs, as every run's input is, for 14 days.

## Other agents, over A2A

A chat whose trigger says `a2a: true` is served to other agents too, over A2A (the Agent2Agent protocol, version 1.0,
its JSON-RPC binding), with a workspace API token ([API tokens](../api.md)) - its workspace, role, scopes and
requests a minute holding as for any request of the public API:

```yaml
trigger:
  chat:
    a2a:
      description: Answers questions about orders.   # its card's; the workflow's description when left out
      examples: ["Where is order A-1042?"]          # up to 10
```

- `GET /api/workflows/<id>/a2a/.well-known/agent-card.json` is its agent card: the workflow's name, what it does,
  its address, and that it takes a bearer token. It is given only to a caller with a token (a viewer's will do):
  nothing of a workspace is shown to anyone without one.
- `POST /api/workflows/<id>/a2a` takes JSON-RPC requests (an editor's token). `SendMessage`: the message's text and
  data parts (data as JSON) are the chat's message, and its `contextId` is the conversation - one is made when it
  has none, and given back. It runs as a chat message does: in order with the conversation's others, given its
  earlier turns (`history`), within the chat's limits. The answer is a task whose id is its run's:
  `TASK_STATE_COMPLETED` with the answer as an artifact (text, and the respond step's body as data when it is a
  record); `TASK_STATE_INPUT_REQUIRED` when the run asks the conversation a question - the next message in the same
  `contextId` is its answer; `TASK_STATE_FAILED` with the chat's error words, never the run's error;
  `TASK_STATE_WORKING` when the run takes longer than the chat's `wait`. `GetTask` (`{id}`) reads a task again,
  from the workflow's history, until it is done.
- `CancelTask` is refused (`-32002`: a run goes on to its end); streaming, push notifications and listing tasks are
  not served (`-32004`); a file part is refused (`-32005`); a request whose `A2A-Version` is of another major version
  than 1 (as `0.3` or `2.0`) is refused (`-32009`); one that says none is taken as 1.0.

A run started over A2A says so in its trigger (`trigger.via` is `a2a`, `trigger.caller` the token's name), and only
such a run is a task there. In a workspace that keeps nothing, a task's answer is given once, when it is made; read
again, a finished task says it is done and holds no answer. An agent of another workflow reaches this one with an
`a2a_agent` tool ([agents elsewhere](ai-agents.md#agents-that-hand-over-and-agents-elsewhere)).

## During a run: saying, asking, files

A run can talk to the person before its answer, ask them something and wait for the reply, and take the files they
send with a message.

```yaml
trigger:
  chat:
    uploads: { max_size: 2MB, max_files: 2, accept: ".pdf,image/*" }   # or uploads: true (5 MB, 3 files, any kind)
steps:
  - chat_message: { say: "Looking up order {{ value.message }}..." }
  - name: size
    chat_message: { ask: "Which size would you like?", timeout: 30m, on_timeout: continue }
  - name: answer
    set: { text: '{{ "Sending size " & steps.size.message }}' }
```

- **`say`** shows a message at once, before the answer: as a `message` event (`{"text"}`) when the answer streams,
  and as `messages` (a list, oldest first) beside `answer` when it is JSON. At most 8,000 characters each.
- **`ask`** is a step that waits, as a form does: the question is the answer to the message that started the run.
  The person's **next message** in that conversation is not a new run - it is the question's answer, and the run
  goes on from there: `steps.<name>.message` and `steps.<name>.files`. Its answer comes back to that message.
  A question waits an hour unless `timeout` says (up to 90 days); then the step fails, or with `on_timeout: continue`
  the run goes on with `timed_out: true`. The run is listed
  among the workflow's runs that wait. A test run or a Preview answers it with `(a sample answer)`.
- **Files**: with `uploads`, the page shows a button to add files, and a front end sends the message as
  `multipart/form-data` (fields `message`, `session`, `person` as JSON text, `password`; each file as a file part).
  Each file is checked by size (`max_size`, up to 10 MB) and kind (`accept`, as a page's file input takes it), at
  most `max_files` a message (up to 10); one that is not is refused, saying why, and nothing runs. The files are the
  run's files - `value.files`, each `{file, name, type, size}`, as a form's files - or the question's
  (`steps.<name>.files`). Without `uploads` a chat takes no files.
- `say` and `ask` work only in a run a chat started; elsewhere `ask` fails the run, saying so.

**Try the chat**, in the trigger's window, runs the workflow as it is in the editor - saved or not, draft or live - on
each message, as Preview does: the model is asked for real, what writes is only shown. The panel keeps the
conversation and sends it with each message; the last run's steps are shown below it.
