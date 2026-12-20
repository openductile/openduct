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
| **Ask for approval** (`approval`) | Approve or reject - or one of its own `choices` (and a comment, with `comment: true`; fields to fill in or change, with `fields`) | `approved`, `decision` (`approved`, `rejected`, `timed_out`, or the choice's name), `comment`, `answered_by`, each field, `edited`, `about` |
| **Wait** for a call (`wait: { webhook: true }`) | A call to its one-time address: any method | `method`, `body`, `query`, `headers` (no credentials) |
| **Wait** until a time (`wait: { until: value.at }`) | The time: 2026-12-01T09:00:00Z, a day, milliseconds since 1970, or a time an expression works out (`timestamp(value.due)`) | `until`, `resumed_at` |
| **Wait** a while (`wait: 2d`) | Up to an hour the run is held; longer, up to 90 days, it is kept on the log | |

Each step that waits has its one-time address **before the run reaches it**, as `{{ links.<step> }}`, so a step
before it sends it: an e-mail or a message with the form's link, an HTTP call that hands the address over as its
callback. A call that comes a moment before the run has stopped is held a few seconds for it. The address takes one
answer - the first in the log, the same on every node; a later one is told it has had its answer - and takes no
other once the run has gone on: opened then, it says what the request came to (see *A late press* below). Reached
again in a loop, the step has a new address each time.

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

**Approve with changes.** An approval takes `fields` as a form step does, each with a `default`: what it holds to
start with, worked out when the run reaches the step. Give it the draft and the person can change it before they
approve: the result carries each field as it was sent, and `edited` names the fields whose answer is not their
`default` (`[reply]`, or `[]` when nothing was changed; a field emptied is one). Send what was approved, not the
draft, and a log can say `sent` or `sent_edited` with no comparison of its own.

```yaml
- name: decide
  approval:
    title: 'Reply to {{ value.name }}?'
    fields:
      - { name: reply, type: long_text, default: '{{ steps.draft.reply }}' }
    approvers: [sales-lead@example.com]
- name: send
  email: { credential: mail, to: '{{ value.email }}', subject: 'Re: your question', text: '{{ steps.decide.reply }}' }
  when: '{{ steps.decide.approved }}'
- name: log
  set: { outcome: '{{ If(Not(steps.decide.approved), "rejected", If(CountRows(steps.decide.edited) > 0, "sent_edited", "sent")) }}' }
```

**The link is not the permission.** An approval's address travels: forwarded, pasted, read by a chat's preview, by
an AI agent. Without `approvers`, anyone who has it can answer. Name the people who decide, and only they, signed in
to the studio, can - whoever else holds the link.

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
| `update` | `false` leaves the message as sent once it is decided (it is changed to say so unless this says) |
| `answer` | `in_chat`: an approval answered by the press of its buttons in the chat, with no page in between (Telegram, Slack, Discord, WhatsApp); `page` (the default) |
| `change` | With `answer: in_chat`: a third button, *Change* - rejected, with a comment that asks for a change |
| `show` | Fields of the run's `value` the message shows, each `{field, label, format}` |
| `files` | The run's files sent with it: a formula giving a file, or a list of up to 4 (see *Showing what is approved*) |

How each looks: Slack, a message with buttons (Block Kit); Teams signed in, an Adaptive Card with buttons, and through a
webhook, links; Telegram, buttons under the message; Discord through a bot, link buttons, and through a webhook,
links; Google Chat, a card with buttons; WhatsApp, the message with each choice's address (WhatsApp lets a business
write first only within 24 hours of the person's last message: past that, send a template with the step's link
before it instead); e-mail, an HTML mail with buttons and its text with the addresses. What the messenger answered
when the question went (a Slack message's `ts`, a Telegram message's id) is the step's `sent`, there to change or
answer that message later. Anyone the message reaches can answer: send it to the people who decide. A test run or a
preview shows the message it would send, and takes a sample answer.

### Asking in the same chat

A chat assistant - a bot people talk to in Telegram, Slack, Discord or WhatsApp - asks "shall I?" in the chat it
is talking in, shows what it would do, and one tap answers. An approval with `answer: in_chat` has buttons that call
back: the press is the answer, with no page in between. An agent's calls are asked the same way
([AI agents](ai-agents.md)), the arguments it would run with shown by `approve.show`.

```yaml
- name: ok
  approval:
    title: 'Send the quote to {{ value.customer }}?'
    via:
      app: telegram
      credential: bot
      to: '{{ value.chat_id }}'       # the chat the run came from
      answer: in_chat
      change: true                     # Approve, Reject and Change
      show:
        - { field: total, label: Total, format: '{{ Text(arg, "#,##0.00") }} EUR' }
        - { field: delivery, label: Delivery }
```

- **What is shown.** The title, the words, and the fields `show` names - each `Label: value`, with a `format` if it
  says (`arg` is the field's value, `args` all of them); a field not given shows *(not given)*. Only fields named,
  never all of them: the message goes to a chat, and what the run read is not posted unless you choose it.
- **Which messengers.** Telegram (the buttons' `callback_data`), Slack (interactive buttons), Discord (a bot's
  buttons, not a webhook's) and WhatsApp (reply buttons; at most three, their words cut to 20 characters). Their
  buttons call back to the bot, so a link preview or a mail filter cannot press them. E-mail, Teams and Google Chat
  keep the page: their buttons open links, and the page's one more press is what keeps a preview from answering.
- **How a press comes back.** To the address the messenger sends the bot's news to: a workflow's trigger on that
  bot - the chat assistant's own. Telegram: the trigger *A message or a button pressed* (`when: update`), which
  takes presses; Slack: the app's *Interactivity* Request URL set to the workflow's address, beside its Event
  Subscriptions; Discord: the trigger *A slash command or a button used*; WhatsApp: *A new message to the business
  number*. The studio takes a press of an approval's button before the trigger sees it - signed as the messenger
  signs its deliveries, the press sealed with the studio's own key, so it cannot be made up or turned into another
  choice - and every other press and message goes to the trigger as before. The presser is told what they did
  (Telegram's notice, `answerCallbackQuery`; a word only they see on Discord), and once the run goes on the message
  is changed to say what it came to, its buttons taken away.
- **Who may press.** `approvers` names people by their messenger id - `telegram:12345`, `slack:U024BE7LH`,
  `discord:80351110224678912`, `whatsapp:34600000000` - or `requester`: the person whose message started the run.
  Asked in the very chat the run came from with no `approvers`, it is `requester`: only the person who asked may
  answer; another's press is told so and changes nothing. The result's `answered_by` says who pressed: *@ana
  (telegram:4242)*.
- **A double tap is safe.** The first answer in the log is the one, as on the page: a second press is told it was
  answered already and changes nothing, and once the run goes on the buttons are gone.
- **Change** answers *rejected*, with the comment *Change it: ask me what to change*: an agent is told, and asks the
  person what to change. An approval with `fields` to change is answered on its page, and so is a form.

### Showing what is approved

An approval of content - a video, a post's picture, a generated document - shows the thing itself, and says which
version it is, so the person approves what they saw.

```yaml
- name: ok
  approval:
    title: Post this video?
    about: 'version {{ steps.render.version }}, {{ Right(steps.render.file.file, 6) }}'   # a file's `file` ends with its SHA-256
    comment: true
    via:
      app: telegram
      credential: bot
      to: '{{ value.chat_id }}'
      files: '{{ steps.render.file }}'
- name: post
  when: '{{ And(steps.ok.approved, steps.ok.about = "version " & steps.render.version & ", " & Right(steps.render.file.file, 6)) }}'
  ...
```

- **`via.files`** sends the run's files with the question, each messenger in its own way: Telegram, the file itself
  (a photo, a video, or a document) with the question as its caption and the buttons under it - or, with more than
  one file or words longer than a caption takes (1,024 characters), the files first and the question after; Slack,
  the question, then each file in its thread (Slack shares an upload a moment later and gives back no message to put
  buttons under); Discord through a bot, the files attached to the question, the buttons under them; WhatsApp, each
  file as its own message, then the question; e-mail, attached. Teams, Google Chat and a webhook's credential take no
  file of a run: each goes by a link.
- **Too large to send.** Each messenger takes files up to its own size: Telegram bots, photos of 10 MB and other files
  of 50 MB; Discord, 10 MiB (more on a boosted server); WhatsApp, pictures of 5 MB, videos and sounds of 16 MB,
  documents of 100 MB; Slack, 1 GB; e-mail, 20 MiB in all, as an `email` step. A larger file goes by a link the
  studio serves until the question expires (7 days at most) - with its admin's file links on ([share a file by
  link](files.md)); with none, the message names the file as too large to send.
- **`about`** is what the approval is about - a version, a file's sha256, a document's number - worked out when the
  run reaches the step (200 characters at most). The message and the page show it small on a line of its own
  (*About: version 3, a1b2c3*), and the answer keeps it as `about`, timed out too, so a later step checks the thing it
  acts on is the one approved. Nothing compares it for you: the workflow says what must match.
- **Old buttons do nothing.** The first answer in the log is the one: a press that comes after, a Telegram callback
  delivered twice, a button of a message an earlier round sent, is told the request has had its answer and changes
  nothing. A step that publishes acts once, on that one answer.

**Its own choices.** `choices` gives an approval its own answers instead of approve and reject - 2 to 5, a button each:
the first is the one that approves (`approved` is true for it alone), and `decision` is the name of the one chosen.
Each says whether it takes a comment: `comment: true` (it may), `false`, or `required` (the page asks for one, and
refuses the answer without it); by default, as the approval's own `comment` says. A messenger's buttons open the page
with the choice made, as approve and reject do; `answer: in_chat` takes approve and reject only.

```yaml
- name: ok
  approval:
    title: Post this video?
    choices: [Post it, { name: Change, comment: required }, { name: Drop, comment: false }]
    via: { app: slack, credential: team, to: '#content', files: '{{ steps.render.file }}' }
```

### Rounds of changes

"Change, redo, ask again" goes round in one run with a **rounds** step: its steps make the thing and end with the
approval about it; while the person answers with a change, it goes round again with what they said.

```yaml
- name: video
  rounds:
    max: 4
    steps:
      - name: render
        http:
          url: https://render.example.com/shorts
          method: POST
          json: { script: '{{ value.script }}', change: '{{ rounds.last.comment }}', round: '{{ round }}' }
      - name: ok
        approval:
          title: 'Post this video? (round {{ round }})'
          about: 'round {{ round }}, {{ Right(steps.render.file.file, 6) }}'
          choices: [Post it, { name: Change, comment: required }, { name: Drop, comment: false }]
          via: { app: telegram, credential: bot, to: '{{ value.chat_id }}', files: '{{ steps.render.file }}' }
          timeout: 1d
- name: post
  when: '{{ steps.video.answer.approved }}'
  ...
```

- **Inside a round:** `round` is which round it is (1, 2, ...), `rounds.last` the answer the round before got - its
  `comment` the change asked for, *shorter hook* - and `rounds.answers` every earlier one; in the first, `rounds.last`
  is null. The thing is made again with the change, not started over.
- **When it ends:** once an answer asks for no change - approved, or answered with no comment (rejected without
  one, a choice that takes none, a timeout that goes on) - or at `max` rounds (1 to 20; 5 when not given). `until`
  says otherwise: an expression on the round's `steps.<name>`, as a repeat's.
- **Its approval:** the last approval among its own steps (not one inside an `if`). Each round's is a wait of its own
  with an address of its own: the run is kept on the log between rounds as any run that waits, a restart changes
  nothing, and an earlier round's buttons were answered already - pressed again, they say so and change nothing.
- **What it gives:** `met` (whether an answer ended it, false when the rounds ran out), `rounds` (how many), `answer`
  (the last round's), `last` (what the last round's steps gave) and `results` (each round's). A rounds step takes no
  `retry` or `on_error`; a step in it that fails fails it.

**Reminders and escalation.** `remind` asks again before a form or an approval expires, so a question nobody saw
on a Friday afternoon is not left to expire quietly. Each reminder goes `after` a while - text, or a formula, so what
is urgent is reminded sooner - where the question went: a reply in its Slack thread, a reply to its Telegram message,
a reply in its Teams channel's thread (a new card in a chat), a reply on Discord, a reply in its Google Chat thread,
the message again on WhatsApp, an e-mail in the same conversation (`In-Reply-To`). Its words are the title, how long
it has waited and when it expires, with the question's buttons - or `text`, which may use `{{ waited }}` (as `4h`) and
`{{ expires }}` (as `16:00 UTC on Sat 19 Dec`). With `to`, it goes somewhere else too, as a question of its own with
the same buttons: escalation. A reminder is dropped once the question has its answer; one at or after `timeout` is
refused when the workflow is checked (a formula's, worked out later, is dropped). At most 5. Reminders are timed as
the timeout is: on the log, sent once by one node at their time, a restart in between changing nothing.

```yaml
- name: decide
  approval:
    title: 'Reply to {{ value.name }} ({{ steps.intent.tag }})'
    via: { app: slack, credential: team-slack, to: '#leads' }
    approvers: '{{ vars.lead_approvers }}'
    remind:
      - after: '{{ If(Or(steps.intent.tag = "pricing", steps.intent.tag = "demo"), "4h", "24h") }}'
      - after: 40h
        to: { app: slack, credential: team-slack, to: '@sales-lead' }   # escalate to someone else
        text: 'Lead from {{ value.name }} waiting {{ waited }}; expires {{ expires }}'
    hours: business            # count only working hours; clock (the default) counts every hour
    timeout: 48h
    on_timeout: continue
```

**Working hours.** `hours: business` counts a step's reminders and its `timeout` in the workspace's working hours:
4 working hours from 15:00 on a Friday, 9 to 5, come at 11:00 on Monday. They are two of the workspace's
[variables](organising.md): `working_hours`, the days, the hours and the time zone in any order
(`Mon-Fri 09:00-17:00 Europe/Madrid`, `Sun-Thu 8-16 Asia/Dubai`), and `holidays`, the days not worked
(`2026-12-25, 2027-01-01`). With no `working_hours`, Monday to Friday, 9 to 5, UTC. The zone is the one the times in
messages and pages are shown in, too.

**The message says what it came to.** Once a question asked with `via` is decided, or expires, its message is
changed to say so and its buttons are taken away - no button is left that does nothing: *✅ Approved by
anna@example.com at 14:03 UTC on Sat 19 Dec (edited)*, *❌ Rejected by ...*, *⌛ Expired at 16:00 UTC on Sat 19 Dec:
nobody answered*. Slack's message is updated (`chat.update`), Telegram's edited (`editMessageText`, its keyboard
gone), the Teams card and the Google Chat card updated, the Discord message edited. WhatsApp and e-mail cannot change
a message sent: they get a short follow-up (an e-mail in the same conversation). A webhook's message cannot be changed
either: the decision follows it. The reminders' copies are changed the same way. `via: { ..., update: false }` leaves
the message as sent. A message that cannot be changed is written in the log, never the run's failure. Updating needs
the sign-in to allow changing what it posted: Teams asks for *ChannelMessage.ReadWrite* and *Chat.ReadWrite*, Google
Chat for *chat.messages* - a credential made before asks again when it is signed in again.

**A late press.** The address of a form or an approval whose run has gone on - answered, or expired - is never a page
that seems never to have been, and never takes an answer. Opened from an old button, it says what it came to, in
plain words: *This request expired at 16:00 UTC on Sat 19 Dec: nobody answered it in time*, or *Approved by
anna@example.com at 14:03 UTC on Sat 19 Dec*. The decision is shown to the people the approval names, signed in (to
anyone of its workspace signed in, when it names nobody); to others, only *This request is closed*. Each late press -
who, when signed in, and from where - is written in the workspace's [audit log](audit-log.md) as `run.late-press`,
with the run and the step.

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
