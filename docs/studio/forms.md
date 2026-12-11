# Forms and runs that wait

In an installation that keeps nothing, a run that waits keeps its record sealed, only until it goes on or its time
runs out (at most 30 days), and a form's page says what is sent is not kept ([Keep nothing](keep-nothing.md)).

**A form trigger** gives the workflow a page: its title, a description, and its fields - text, long text, number,
e-mail, date, dropdown, checkbox (one box, or several choices), file upload - each with a label, help text, whether
it must be filled in, and its own limits (lengths; a number's or a date's least and greatest; a file's largest size,
up to 2 MB, and its kinds, as `.pdf,image/*`). The builder lists the fields and shows a preview of the page. The
browser checks each field as the page marks it; the server checks the answer again the same way, and shows the page
again, saying what is wrong, when it is not right. A good answer starts a run with the answers as `value` (a file as
`{name, type, size, base64}`), then the page thanks the person - or sends them on to an address of yours.
Protection: a page carries a token of its own (a day long), so an answer comes from the page it was given on and
another site cannot post one through someone's browser; a form may ask for a password; and one address may send a
form at most 10 answers a minute (`rate_limit`, 0 for no limit; counted on each node).

```yaml
trigger:
  form:
    title: Contact us
    fields:
      - { name: email, type: email, required: true }
      - { name: topic, type: dropdown, options: [Order, Return, Other] }
      - { name: message, type: long_text, max_length: 2000 }
    thanks: Thank you - we answer within a day.     # or redirect: https://example.com/thanks
```

**A step that waits** stops the run where it is - it is not held in memory - and keeps what the run has done so
far on the log. The run goes on from that step when its answer comes: the steps before it are not run again, their
results taken as they were. A restart, or the loss of the node the run was on, changes nothing; any node takes the
answer. The run's history shows it as **waiting** (and the workflow's **Runs** lists what each waiting run waits for,
until when, and its form's address), then as one run from its start to its end.

| Step | Waits for | Its result |
|---|---|---|
| **Ask with a form** (`form`) | A form filled in, on its own page | `steps.<name>.<field>`, and `answered_at` |
| **Ask for approval** (`approval`) | Approve or reject (and a comment, with `comment: true`) | `approved`, `decision` (`approved`, `rejected`, `timed_out`), `comment`, `answered_by` |
| **Wait** for a call (`wait: { webhook: true }`) | A call to its one-time address: any method | `method`, `body`, `query`, `headers` (no credentials) |
| **Wait** until a time (`wait: { until: value.at }`) | The time: 2026-12-01T09:00:00Z, a day, milliseconds since 1970, or a time an expression works out (`timestamp(value.due)`) | `until`, `resumed_at` |
| **Wait** a while (`wait: 2d`) | Up to an hour the run is held; longer, up to 90 days, it is kept on the log | |

Each step that waits has its one-time address **before the run reaches it**, as `{{ links.<step> }}`, so a step
before it sends it: an e-mail or a message with the form's link, an HTTP call that hands the address over as its
callback. A call that comes a moment before the run has stopped is held a few seconds for it. The address takes one
answer - the first in the log, the same on every node; a later one is told it has had its answer - and is gone once
the run has gone on. Reached again in a loop, the step has a new address each time.

A form or a call waits `timeout` (7 days unless it says; at most 90 days); with `on_timeout: fail` (the default) the
step then fails, with `on_timeout: continue` the run goes on with `timed_out: true` - an *if* after it takes the
other way. Texts of a form step may be formulas, worked out when the run reaches it (`Refund {{ value.amount }}?`),
and a dropdown's choices may come from the run (`options: '{{ steps.list.names }}'`). **Preview** does not wait: a
step that waits takes a stand-in answer (each field's *filled in with*, or a sample of its kind; an approval is
approved, by the first person it names) and nothing is changed. **Run** in the editor cannot wait, and says so
before it starts; a live workflow's runs wait there.

**Who answered an approval.** `answered_by` is the e-mail address of the person who pressed the button, when they
were signed in to the studio in that browser and are one of the workflow's workspace - otherwise null, as on a
timeout. With `approvers` (e-mail addresses, or a formula giving them: `'{{ settings.approvers }}'`), only those
people, signed in, may answer: anyone else - an AI agent that saw the link among them - is refused, and the run keeps
waiting. The page says that only the people the approval names may answer, never who they are; one that names nobody
once worked out is an error, never a page anyone may answer.

```yaml
steps:
  - name: tell
    email: { credential: mail, to: boss@example.com, subject: 'Refund {{ value.amount }}?', text: 'Answer here: {{ links.decide }}' }
  - name: decide
    approval: { title: 'Refund {{ value.amount }} on {{ value.order }}?', comment: true, timeout: 3d, on_timeout: continue }
  - if: { when: "{{ steps.decide.approved }}", then: [...], else: [...] }
```

**Asking in a messenger.** A form step or an approval with `via` sends its question itself - to Slack, Microsoft
Teams, Telegram, Discord, Google Chat, WhatsApp or e-mail, with the workspace's own credential for that app (a bot's
token, a webhook, a sign-in; for e-mail, an SMTP one) - and the run waits as it does for any form. An approval's
message has a button for each choice; a form's has one button (`button`, *Answer* unless it says). Each button opens
the step's page - an approval's with its choice made - and one more press sends the answer, so a messenger's link
preview, or a mail filter that opens links, answers nothing.

```yaml
- name: decide
  approval:
    title: 'Refund {{ value.amount }} on order {{ value.order }}?'
    description: 'Asked by {{ value.customer }}'
    via: { app: slack, credential: team-slack, to: '#refunds' }
    approvers: [finance-lead@example.com, cfo@example.com]   # only they may answer, signed in to the studio
    timeout: 2d
    on_timeout: continue          # no answer in 2 days: the run goes on, approved false, decision timed_out
- name: details
  form:
    title: What size should we send?
    fields: [{ name: size, type: dropdown, options: [S, M, L] }]
    via: { app: email, credential: shop-mail, to: '{{ value.email }}', subject: 'One question about your order', button: Choose a size }
```

| `via` | What it is |
|---|---|
| `app` | `slack`, `teams`, `telegram`, `discord`, `google_chat`, `whatsapp` or `email` |
| `credential` | The credential it is sent with |
| `to` | Whom it goes to: a Slack channel (`#refunds` or its id), a Teams channel's id (with `team`) or a chat's, a Telegram chat's id, a Discord channel's id, a Google Chat space (`spaces/AAAA`), a WhatsApp number with its country code, e-mail addresses. A webhook's credential has its own place and needs none |
| `team` | Teams: the team whose channel `to` is |
| `text` | The message (the title, and the description under it, unless it says) |
| `subject` | E-mail: its subject (the title unless it says) |
| `button` | A form's button in the message |

How each looks: Slack, a message with buttons (Block Kit); Teams signed in, an Adaptive Card with buttons, and through a
webhook, links; Telegram, buttons under the message; Discord through a bot, link buttons, and through a webhook,
links; Google Chat, a card with buttons; WhatsApp, the message with each choice's address (WhatsApp lets a business
write first only within 24 hours of the person's last message: past that, send a template with the step's link
before it instead); e-mail, an HTML mail with buttons and its text with the addresses. What the messenger answered
when the question went (a Slack message's `ts`, a Telegram message's id) is the step's `sent`, there to change or
answer that message later. Anyone the message reaches can answer: send it to the people who decide. A test run or a
preview shows the message it would send, and takes a sample answer.

**A workflow run by another that waits.** A step of a workflow a `run_workflow` step runs that waits - a form, an
approval, a call, a time, an agent's tool a person approves first - makes the run that ran it wait too, at that step:
the wait is listed among that workflow's own waiting runs (its question, its form, until when), and is answered there,
on its page or in a messenger, as any; while it waits, the run's history shows what the other workflow did so far,
under the step (`place`: `<step>:run`). The answer goes to the step that waited, and both workflows go on from where
they were: neither runs again a step that had ended. A workflow run by one run by another waits the same way, as deep
as workflows run one inside another (4). Its time runs out as its own step says (`timeout`, `on_timeout`): failing,
it fails that workflow, and the step that ran it; the run ends with its answer or its time, as any run that waits.
Its address is the `run_workflow` step's - `{{ links.<step> }}` in the workflow that runs it - and the same for each
of the other workflow's steps that wait, one at a time: hand it out just before the step that waits, or let that step
send it (`via`). The other workflow does not wait where the run that runs it cannot: in a test run or a preview (a
sample answer stands in), in a branch or an item that goes at the same time as others, in a repeat, as an agent's
tool, or under a workflow started by a topic or by failures whose trigger does not say `may_wait: true` - there, its
step that waits fails, saying so.

Limits: a workflow started by a topic, or by one workflow's failures, waits only when its trigger says
`may_wait: true`, and then the messages after a run that waits do not wait for it
([triggers](triggers.md#runs-that-wait-in-a-workflow-started-by-a-topic-or-a-failure)); at most 10,000 runs of one
workflow wait at once, each keeping at most 8 MB of what its steps did; a form's answer is at most 3 MB, its files
2 MB together. The addresses start with `--studio-url` (`OPENDUCT_STUDIO_URL`, as `https://flows.example.com`), else
the first `--studio-host`, else the studio's own address. A run edited while it waits goes on with the workflow as it
is then; if the steps before its wait changed, it fails, saying so. A link shown in a chat may be opened by the chat's
preview: give people a form or an approval (opening its page answers nothing), not a wait for a call.
