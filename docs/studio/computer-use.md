# Computer use: a model works a desktop

Some programs have neither an API nor a web page: a ledger on Windows, a clinic's booking
program, an old terminal. A `computer` step gives a model a desktop to work such a program on. The model is sent a
picture of the screen and answers with what to do - click here, type this, press these keys - and is sent the next
picture, until the task is done.

## The desktop is yours to run, and is never OpenDuct's own machine

Whoever runs the installation runs a desktop for this and names it when OpenDuct starts:

```sh
openduct start --desktop office=10.0.0.12:5900 --desktop lab=desk.internal:5901
```

A desktop is any machine or container with a VNC server: a Linux desktop in a container, a Windows VM with a VNC
server installed. A step names a desktop by the admin's name and can reach no other address. Give the desktop only
what the task needs - one program, one account with no more rights than the work takes - because a model acts on
whatever is there, and a page or a document on the screen can try to talk it into something else. Every workspace
of the installation may use every desktop named; one run at a time works a desktop.

VNC's own sign-in is taken (none, or a VNC password - a `vnc` credential holds it); a server set to another kind
of sign-in (Apple's, VeNCrypt, TLS) is refused with its name. What goes over a VNC connection is not encrypted:
keep the desktop on a network the installation trusts, or behind a tunnel.

## The step

```yaml
- name: export
  computer:
    credential: model              # an ai credential whose model offers computer use
    desktop: office                # the admin's name for it
    desktop_credential: office-screen
    instructions: Do only what the task says. Never delete, pay or send anything.
    input: Open the ledger program and export last month's summary as monthly-summary.csv.
    max_actions: 60
```

| Setting | |
|---|---|
| `credential`, `model` | The model: the credential's API says which form it is asked in (below). |
| `desktop`, `desktop_credential` | The desktop by the admin's name, and its `vnc` credential when it has a password. |
| `input`, `instructions` | The task, in full; and how to go about it. |
| `max_actions` | 30; at most 200. One more is not done, and the model is told so. |
| `timeout` | 10m; at most 30m. `max_tokens` (2048 an answer) and `max_total_tokens` (500,000) bound the model. |
| `approve` | `none`, or `all`: a person approves each action that changes anything, in the studio, before it happens. |
| `settle` | How long the desktop is left after an action before it is looked at: 800ms. |
| `tool` | The computer tool the model takes, when not the newest (below). |
| `sample` | What a test run gives. A test run and a preview connect to nothing. |

The result is `{text, actions: [{n, did, ms, picture, error}], pictures: [files], turns, tokens, desktop}`: what
the model said at the end, each action in words (`click at 150,70`, `type "..."`, `press ctrl+s`), and every
picture the model was sent, kept as the run's files. Each action is also written to OpenDuct's log
(`openduct::audit`). A desktop larger than 1280 by 800 is shown to the model smaller, in proportion; the places it
names are turned back into the desktop's.

A model that answers in words without once looking at the desktop or acting on it fails the step, with its words in
the error: it did not do the task. A model with no computer tool of its own answers so - a general chat model, a
small local one. A step that fails keeps what it had done in its record beside the `error`: its actions, pictures,
turns and tokens.

**Stopping.** While a session runs, the studio shows it with a Stop button (`GET /api/computer`, `POST
/api/computer/sessions/<id>/stop`, an editor's): the session ends before its next action, and the step fails saying
a person stopped it. Sessions are those of the node that answers. **Approving.** With `approve: all` each action
waits for a person, as an agent's commands do; a check the model's provider wants acknowledged (OpenAI's pending
safety checks) always waits for one.

## Which models, and in which form

| The credential's API | The form | `tool` |
|---|---|---|
| `messages` (Anthropic) | The computer toolset: `{"type": "computer_toolset_20260801"}`, actions as tool calls named for the action, results that name the toolset. The default. | `computer_toolset_20260801` |
| `messages` (Anthropic), earlier models | One tool named `computer` with the display's size, the action in the call's input, and a beta header (`computer-use-2025-11-24`, `computer-use-2025-01-24`). | `computer_20251124`, `computer_20250124` |
| anything else (OpenAI's Responses API) | `{"type": "computer"}`: `computer_call` items holding actions, each answered with a `computer_call_output` picture, the next request naming the last response. | `computer` |

Each form was written from its provider's published API description (read on 2026-11-28); the fields of OpenAI's
`scroll`, `keypress`, `drag` and `move` actions are as its earlier description of them gave. Name the model that
offers computer use in the credential or the step.

**Tested** against a stand-in VNC server (RFB 3.8, with and without the password check, a picture that changes
when clicked) and model answers written in each provider's form. Not yet run against a real VNC server - the
password check's answer has been compared only with OpenDuct's own - nor against a live model of either provider.
