# OpenCode

The [OpenCode](https://opencode.ai) coding agent on a server of your own: start a session in a project's folder,
send it a task - fix an issue, write a test, review a change - wait until it is done, and read its reply.

## Source

Written by hand from OpenCode's documentation, read on 2026-12-19: the
[API reference](https://opencode.ai/docs/build/api) and the OpenAPI 3.1 description it is made from
(<https://opencode.ai/docs/openapi.json>) for every path, parameter and answer, and
[Web](https://opencode.ai/docs/web) for running the server and signing in to it. The reference calls the API
experimental, and marks the wait request experimental by name. Labels and descriptions are our own words.

## The server

OpenCode answers these requests when it runs as a server, on the machine that holds the code:

```sh
OPENCODE_PASSWORD="a-long-secret" opencode serve --port 4096
```

It listens on `127.0.0.1` unless `--hostname` says otherwise. Without `OPENCODE_PASSWORD` it makes a new password at
each start and prints it. An address on your own network is reached only when OpenDuct was started with
`--allow-private-network`.

## Signing in

The server's address (`http://127.0.0.1:4096`) and its password. Requests carry HTTP Basic sign-in; the user name is
always `opencode`.

## Actions

- **Get the server's details** (`get_info`): its version and addresses. It is what Check asks.
- **Start a session** (`create_session`): in a folder on the server, with a title, an agent and a model if you name
  them. It gives the session's `id`.
- **Send a task** (`send_message`): a message to a session, which starts the agent. It answers once the message is
  taken, not when the agent is done.
- **Wait until a session is done** (`wait_for_session`): up to five minutes; at once when the agent is idle.
  Experimental in OpenCode.
- **Look up a session** (`get_session`): its title, folder, cost, tokens, and how its last run ended (`outcome`:
  `succeeded`, `failed` or `interrupted`).
- **List sessions** (`list_sessions`): by folder or by words of the title.
- **List the sessions at work** (`list_active_sessions`): those whose agent runs right now.
- **List a session's messages** (`list_messages`): tasks (`user`), replies (`assistant`, their words under
  `content`), and how each run ended (`idle`). The newest reply: `type: assistant`, `order: desc`, `limit: 1`.
- **Stop a session's agent** (`interrupt_session`).

A workflow that has the agent propose a fix: start a session in the repository's folder, send the task, wait, then
list the newest assistant message.

## Triggers

None: the server's events are a stream a client stays connected to, not deliveries to an address.

## Not done

- Permission requests and forms the agent raises while it works (answer them in OpenCode, or give the session
  `permissions` of its own through an `http` step), files attached to a message, forking, moving and deleting
  sessions, shell commands, the event stream, pairing codes.
- A wait longer than five minutes: ask `wait_for_session` again, or look at `list_active_sessions`.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-19): `tests/`, with made-up values in the shapes the reference
gives. The words of the two refusals are made up - the reference gives a refusal's fields (`_tag`, `message`), not
its words.

```sh
openduct app check apps/opencode --bar 80
openduct app test apps/opencode
```
