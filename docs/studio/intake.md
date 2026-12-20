# A conversation that fills in fields

A tenant reports a leak on WhatsApp, a customer asks for a quote, a patient books a visit: before anyone can act, a
few things must be known - which flat, what kind of problem, how urgent. People do not answer a form. They write
"hi", then "the sink in 12B is leaking", then send a photo, and change their mind half way.

The **Fill in fields by conversation** step (`intake`) collects those things one message at a time. Each message a
person sends starts a run; the step reads what the message gives for the fields, keeps it in the conversation's
record, and says what to send back - the next question, a summary to confirm, or a thank-you. When every field is
filled and confirmed, the run goes on to do the work: make the ticket, book the visit.

```yaml
format: 2
name: Maintenance requests on WhatsApp
trigger:
  whatsapp:
    when: new_message
    credential: whatsapp
    gather: { wait: 4s }           # "hi" + "the sink" + "is leaking" read as one message
sample:
  from: "447700900123"
  message: { type: text, text: { body: "Hi, the sink in flat 12B is leaking" } }
steps:
  - name: report
    intake:
      key: '{{ value.from }}'
      message: '{{ Coalesce(value.gathered_text, value.message.text.body) }}'
      choice: '{{ value.message.interactive.button_reply.id }}'
      file: '{{ value.message.image }}'
      credential: model
      fields:
        - { name: unit, ask: "Which flat or unit is it?" }
        - { name: issue_type, ask: "What kind of problem is it?", choices: [Plumbing, Electrical, Heating, Appliance, Other] }
        - { name: description, ask: "Please describe the problem." }
        - { name: urgency, ask: "How urgent is it?", choices: [Emergency, Soon, Can wait] }
        - { name: photo, ask: "Can you send a photo? (or say skip)", type: file, required: false }
  # The step sends nothing itself: the channel's own step sends its reply.
  - name: answer
    if:
      when: '{{ And(CountRows(steps.report.buttons) > 0, CountRows(steps.report.buttons) <= 3) }}'
      then:
        - whatsapp: { action: send_buttons, credential: whatsapp, to: '{{ value.from }}', text: '{{ steps.report.reply }}', buttons: '{{ steps.report.buttons }}' }
      else:
        - whatsapp: { action: send, credential: whatsapp, to: '{{ value.from }}', text: '{{ steps.report.reply_with_choices }}' }
  - where: '{{ steps.report.stage = "done" }}'
  - name: ticket
    set:
      unit: '{{ steps.report.record.unit }}'
      issue: '{{ steps.report.record.issue_type }}'
      urgency: '{{ steps.report.record.urgency }}'
      details: '{{ steps.report.summary }}'
```

A conversation with it:

| The tenant sends | The step's `stage` | It replies |
|---|---|---|
| Hi, the sink in flat 12B is leaking | `asking` | How urgent is it? *(Emergency, Soon, Can wait)* |
| *taps* Soon | `asking` | Can you send a photo? (or say skip) |
| skip | `confirm` | Please check: Unit: 12B, Issue type: Plumbing, Description: the sink is leaking, Urgency: Soon. Is this right? Reply yes, or say what to change. *(Yes, Change something)* |
| sorry, it's 12C | `confirm` | The summary again, with Unit: 12C |
| yes | `done` | Thank you, that is everything. - and the run goes on to make the ticket |

The first message gave three fields at once, so the step asked only for the fourth. A correction replaced a value.
The tap and the "yes" were read without a model.

## The model reads, rules decide

Each message goes through the same turn:

1. **The record** of the conversation is read: the fields found so far, the field asked, the tries, the stage. A
   new sender starts one, and so does a record left untouched for `expires` (2 days unless said) or one that is
   done.
2. **A restart word** (`start over`, `restart`, `reset`) clears it and asks the first question again.
3. **A tapped button** fills its field as it is - no model. So does a choice written out as it is ("soon!"),
   a yes to the summary, a skip word for a field that may be left empty, and a file for a field that takes one.
4. **Anything else is read by the model.** It is given the message, the fields (names, types, choices, what each
   is) and the question just asked, and answers with a value - or nothing - for each field. Nothing more: it does
   not choose what to ask, does not write the reply and does not decide when the conversation is over.
5. **Each value is checked.** A choice must be one of the field's choices (letters' case and spaces aside, and kept
   as the step writes it); a number must be a number, a date a date (`2026-12-14`), yes or no a yes or no. A value
   that does not fit is not kept: the step's result says why, in `refused`. A value that fits replaces what was
   there, so "actually it's 12C" corrects the unit.
6. **Rules decide what comes next.** The first required field still empty is asked, with buttons when it has
   choices. A message that gives nothing for the field asked is a try: past `attempts` (2) tries for one field, the
   stage becomes `hand_off`, a person takes it from there, and what the person sends next is kept with the record
   but not answered. When every field is filled, the summary is shown to confirm (unless `confirm: false`): "yes"
   ends it, "change" asks which field to ask again, and anything else is read as a correction and shown again.

**Why only the model reads.** A model is good at the part rules cannot do: finding "12B", "plumbing" and "leaking"
in "the sink in 12B is leaking", in any language and any spelling. It is less sure at the rest. Asked to run the
conversation, a model may skip a question, invent a value, promise what nobody will do, or forget a field when the
talk wanders. Here every question, every reply, the order fields are asked in, the count of tries and the moment it
is done are the step's own - written in its settings, the same for every person, and tested without a model. The
model's part is small and checked: what it reads is held to the field's type and choices before it is kept.

## Settings

| Setting | What it is |
|---|---|
| `key` | Whose conversation: a formula, `{{ value.from }}` for a messenger's sender. Each key has its own record |
| `message` | What the person wrote. With a trigger that gathers bursts, `{{ value.gathered_text }}` |
| `choice` | The id of a button the person tapped, when the message is a tap: the step's buttons have their choice as their id |
| `file` | A file the message came with (a photo, a document), for a field of `type: file` |
| `credential` | The AI credential whose model reads the messages. Without one, each message is taken as the answer to the field asked, as it is written |
| `model`, `instructions` | Another model of the credential; a few words more for the model about the messages it reads ("Units are written like 12B") |
| `fields` | The fields to fill, at most 30, each: `name` (letters, digits and `_`), `ask` (the question), `type` (`string` unless said, `number`, `integer`, `boolean`, `date`, `file`), `choices` (a list: the answer must be one of them, offered as buttons), `required` (true unless said - a field that is not is asked once and may be skipped), `label` (its name in the summary; `issue_type` reads as "Issue type"), `description` (for the model: what the field holds) |
| `store` | Where the records are kept: a data table, `{ table: intake }` unless said; or `{ store: postgres, credential: app-db, table: intake, create: true }`, `{ store: redis, credential: cache }`, `{ store: mongodb, credential: crm, collection: app.intake }` - kept as an [AI agent's memory](ai-agents.md) is, one record a key |
| `attempts` | How many messages that give nothing for a question are taken before the conversation is handed off: 2 unless said, 1 to 10 |
| `restart_words`, `yes_words`, `skip_words` | The words that start over (`start over`, `restart`, `reset`), confirm (`yes`, `ok`, `correct`...) and leave an optional field empty (`skip`, `no`, `none`...): letters' case, spaces and marks aside |
| `confirm` | Show the summary to confirm before done: true unless `false` |
| `expires` | How long a record is kept untouched before the next message starts a new one: 2d unless said, 1m to 365d |
| `word_with_model` | Ask the model to put the step's own sentences into the person's language. Off unless `true` - see below |
| `texts` | The step's own sentences, each by name, in place of the English ones: `again` ("Sorry, I did not get that."), `restarted`, `check` ("Please check:"), `confirm`, `change`, `yes_button`, `change_button`, `done`, `hand_off`, and `start` (said before the first question; nothing unless set) |

## What it gives

| Field | What it is |
|---|---|
| `stage` | `asking`, `confirm`, `done`, `hand_off` or `restarted` |
| `reply` | What to send back, in the step's own words |
| `buttons` | The buttons to send with it, each `{id, title}`: a field's choices, yes or no, or Yes and *Change something*. Empty when there are none |
| `reply_with_choices` | The reply with the choices written after it - for a channel with no buttons, or more choices than its buttons take |
| `asked`, `attempts` | The field being asked, and the tries for it so far |
| `record` | Every field, with its value or `null` |
| `found`, `refused` | What this message gave, and what it gave that did not fit, with why |
| `missing` | The required fields still empty |
| `summary` | The fields as lines, `Label: value`, once it is confirmed or done |
| `turn`, `key`, `new`, `expired` | Which message of the conversation this was, whose, and whether it began a new record (`expired`: the last one was untouched too long) |
| `read`, `model`, `usage` | How the message's words were read (`model`, `recording` or `rules`), and the model's name and tokens |

The step sends nothing. Send `reply` and `buttons` with the channel's own step (WhatsApp's buttons take up to three,
each title up to 20 characters; a list takes ten rows), and act on `stage`: `done` to do the work, `hand_off` to tell
the team.

## What the model is sent, and what it is not

The model is sent this message - masked, as every request to a model is ([keep nothing](keep-nothing.md)) - and the
fields. It is **never** sent the key (a person's phone number, as a messenger's sender), the person's name, the
record, the values found before or any earlier message: each message is read by itself, against the question just
asked. A correction is read the same way: "it's 12C" is enough to find a unit.

With `word_with_model: true`, the model is also given the reply's sentences - the step's own questions and words
only, never a value from the record and never the summary's values - and asked to put them into the language of the
person's message. Its answer must give one sentence for each, or the reply stays as written. The choices on the
buttons stay as written, so a tap still matches.

## Where the record is kept

Each key's record is kept under the workspace, the workflow and the step, so no other workflow or step reads it: by
default a row of the data table `intake` (with the columns `key`, `turns` and `forget_at`, which the studio offers to
make), or a row, key or document of a store of the workflow's own. It is forgotten `expires` after its last message.

The record holds the fields and, for each message, what it said, what was found and what was asked next - the last
50 messages, each cut to 1,000 characters, and within the 64 KiB a data table's row holds. Where the installation
keeps nothing ([keep nothing](keep-nothing.md)), a record OpenDuct keeps (a data table, the broker) is refused when
the workflow is saved; keep it in a store of your own - postgres, redis or mongodb - instead.

## Two messages at once

One person's messages must be read one after another: two runs of the same conversation at once would each read the
record before the other kept it, and one would lose what the other found. The step reads and keeps each key's record
one run at a time on its node. Across a cluster, and to keep the order the messages came in, let the trigger line
them up ([messages that come in bursts](triggers.md#messages-that-come-in-bursts)):

- The messaging apps already run one sender's messages one after another. A webhook needs `key` - the same formula
  as the step's.
- `gather` takes a burst ("hi", "the sink", "is leaking") as one message, read once.
- `one_at_a_time: true` is the safe setting when the workflow waits (an approval, a form, a time) after the step:
  what the sender writes meanwhile runs after it, in order.

## Trying it

- **A test run** asks no model and keeps nothing: each message is read as the answer to the field asked, and the
  result says so (`test`).
- **The step's window** plays a conversation: write a few messages a person might send, tap *Play*, and see each
  reply, stage and the record after it. It is played by rules alone unless *Read with the model* is on, when the
  credential's model reads each message for real. Nothing is kept and nothing is sent.
- **A kept case** ([kept cases](cases.md)) plays a whole conversation with no model: `conversation` is the messages,
  each a run in turn, the record held from one to the next; `turns` gives the model's recorded answers, one for each
  message whose words are read; `expect` and `checks` are of the last message's run.

```yaml
# The tenant gives three fields at once, taps the urgency, corrects the unit and confirms.
conversation:
  - { from: "447700900123", message: { text: { body: "Hi, the sink in flat 12B is leaking" } } }
  - { from: "447700900123", message: { interactive: { button_reply: { id: Soon } } } }
  - { from: "447700900123", message: { text: { body: skip } } }
  - { from: "447700900123", message: { text: { body: "sorry, it's 12C" } } }
  - { from: "447700900123", message: { text: { body: "yes" } } }
turns:
  report:
    - says: { unit: 12B, issue_type: Plumbing, description: the sink is leaking }
    - says: { unit: 12C }
expect:
  steps:
    report: { stage: done, record: { unit: 12C, urgency: Soon } }
```

## What it does not do

- It does not send: the channel's step does, so the same step serves WhatsApp, Telegram, a chat, SMS or email.
- It does not ask follow-up questions of its own or answer questions about the fields: a person who asks "why do
  you need that?" is asked the field again, and handed off after the tries.
- It fills one record per key at a time. A second request by the same person starts after the first is done.
- Values are checked for their type and choices only: whether a unit exists is the next step's to check.
