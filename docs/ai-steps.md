# AI steps

Every AI step takes an `ai` credential - a model's address, its key and its API's shape - and records the same
things in a run: the model's answer, `model`, `usage` (tokens in and out), the `transcript` (every message sent, then
the answer) and `metrics` (latency, tokens a second). A **test run** asks no model: each step shows the request it
would send, with the key as `•••`, and a stand-in for the answer. A **preview** asks the model for real.

Tokens in (`usage.prompt_tokens`) are all the model's service says it read: a `messages` service reports what it read
from its cache, and what it wrote to it, beside what it read afresh (`cache_read_input_tokens`,
`cache_creation_input_tokens`), and the three are added. A service that reports no cached part is counted by what it
does report. `usage` also says the cached parts on their own (`cache_read_tokens`, `cache_write_tokens`), and a price
list may price them apart ([what models cost](studio/cost.md)).

| Step | What it gives |
|---|---|
| **Ask AI** (`ai`) | The model's answer, in one form whatever the model; with a `schema`, JSON held to it |
| **Classify text** (`classify`) | The `category` it chose (or `categories`), and that category's steps run |
| **Sentiment** (`sentiment`) | A `label` (positive, neutral, negative, or your own) and a `score`, and the label's steps run |
| **Extract fields** (`extract`) | `json`: named fields with types pulled out of a text |
| **Summarise** (`summarise`) | A `summary` of a text, or of a list of texts, however long |
| **Embed text** (`embed`) | Vectors, for search |

Ask AI takes `prompt` (or `messages`), `system`, `files`, `fallback`, `response_format` (or `json`), `temperature`,
`top_p`, `max_tokens` and `stop`, beside `credential` and `model`. Embed text takes `input`, and a `model` - the
credential's embedding model when left out. Agents, memory, documents and computer use are steps of their own:
[AI agents](studio/ai-agents.md), [documents](studio/documents.md), [computer use](studio/computer-use.md).

Beside their own settings, classify, sentiment, extract and summarise take the model's: `credential`, `model` (the
credential's when left out), `temperature`, `top_p`, `max_tokens`, `files`, `fallback`, and `instructions` - more for
the model to go by, beside the step's own. A sampling setting the model refuses (`temperature`, `top_p`) is left out
and the model asked again; so is a way of saying no thinking its service does not take - at most twice in all.
`metrics.ignored_settings` names what was left out. A model has 180 seconds to answer a call.

**`max_tokens` is the answer's** (1,024 unless set, at most 1,000,000). Some services let a model think before it
answers and count that against the same limit, so a short limit could give an answer cut off in its first lines, or
none. A step therefore asks for no thinking; a service that wants that said another way is asked again its way. An
agent's `thinking: true` lets its model think as its service does by default - give `max_tokens` room for it
([AI agents](studio/ai-agents.md)). A `messages` service is told so in the one
way that shape has. The chat completions shape has no one word for it, so the credential says which its service
takes, as its `no_thinking`: `reasoning_effort` (the request carries `"reasoning_effort": "none"`), `reasoning`
(`"reasoning": {"effort": "none"}`), `enable_thinking` (`"chat_template_kwargs": {"enable_thinking": false}`,
for servers that fill a model's own template), `thinking` (`"thinking": {"type": "disabled"}`), `think`
(`"think": false`) or `none` - in the studio, the credential's *Turn thinking off with*, under *Address and
API*. A credential that names none sends nothing - but one made from the Ollama choice, whose service takes
`reasoning_effort`: a thinking model there is asked not to think, in an agent's turns too, so that structured
answers and tool calls have the whole of `max_tokens`. A service that refuses the word is asked again without
it. An answer that ends at the limit with no text at all fails the step, saying to raise `max_tokens`, rather
than passing on an empty text.

## Answers held to a schema

Classify, sentiment and extract - and Ask AI with a `schema` - ask for JSON and check it:

1. The answer is read leniently: JSON alone, in a fenced block, or with words around it.
2. It is checked against its JSON schema.
3. On a mismatch the model is asked **once more**, told what is wrong (`$.amount: number or null, not a text`).
4. A second miss fails the step, as a model that does not answer does: its retries and `on_error` apply.

Both calls are in the step's `transcript`, their tokens in its `usage`, and `metrics.repairs` is 1.

The schema keywords checked: `type`, `enum`, `const`, `properties`, `required`, `additionalProperties`, `items`,
`minItems`, `maxItems`, `uniqueItems`, `minLength`, `maxLength`, `pattern`, `minimum`, `maximum`, `exclusiveMinimum`,
`exclusiveMaximum`, `multipleOf`, `anyOf`, `oneOf`, `allOf`, `nullable`, `format` (`date`, `date-time` and `email` are
checked), and `$ref` to the schema's own `$defs` (or `definitions`). `description`, `title`, `examples`, `example`,
`default`, `$schema`, `$id`, `$comment`, `readOnly`, `writeOnly`, `deprecated`, `propertyOrdering`, `strict` and any
`x-...` keyword are notes for the model. Any other keyword is refused when the workflow is checked, rather than passed
over. A schema is at most 64 KiB, 32 levels deep, and follows at most 16 `$ref`s in a chain.

```yaml
- name: plan
  ai:
    credential: model
    prompt: 'Plan {{ value.days }} days in {{ value.city }}'
    schema:
      type: object
      properties:
        days: { type: array, items: { type: string }, minItems: 1 }
      required: [days]
# steps.plan.json.days
```

## Classify text

```yaml
- name: sort
  classify:
    credential: model
    text: '{{ value.subject }}. {{ value.text }}'
    categories:
      - name: refund
        description: Asks for money back
        steps:
          - topic: { name: refunds, value: '{{ value }}' }
      - name: bug
        description: Something does not work
        steps:
          - slack: { credential: team, channel: "#bugs", text: '{{ value.text }}' }
      - question            # a name alone: no description, no steps
    default:                # when none fits: the category is other
      - topic: { name: support.other, value: '{{ value }}' }
```

- `categories`: 1 to 50, each a name or `{name, description, steps}`; names are unique (whatever their case), 1 to
  100 characters, and not `other`; a description is at most 2,000 characters.
- `other` (true unless set to false): the model may answer `other` when none fits, and `default`'s steps run. With
  `other: false` it must choose one of the categories.
- `several: true`: every category that fits, in `categories`; each one's steps run, in the order they are listed.
- The result: `category` (the first chosen), `categories` (all of them). A name the model gives in another case is the
  category's own; anything else is asked again.
- On the canvas, each category is a branch with its own steps, and other is the last one.

## Sentiment

```yaml
- name: mood
  sentiment:
    credential: model
    text: '{{ value.review }}'
    labels:                 # optional: positive, neutral, negative when left out
      - positive
      - neutral
      - name: negative
        description: Unhappy, angry or disappointed
        steps:
          - slack: { credential: team, channel: "#care", text: 'Unhappy: {{ value.review }}' }
```

The result: `label`, and `score` - how strongly the text carries it, from 0 to 1. Labels are 2 to 50, as categories
are; each label's steps run when it is the one.

## Extract fields

```yaml
- name: lead
  extract:
    credential: model
    text: '{{ value.text }}'
    fields:
      - { name: name, description: "the person's full name" }
      - { name: email, type: string, required: true }
      - { name: seats, type: integer, description: how many they ask for }
      - { name: start, type: date }
      - { name: wants, type: list }
# steps.lead.json.email
```

- `fields`: 1 to 100, each a name or `{name, type, description, required}`; a name is letters, digits and `_`,
  starting with a letter, at most 64. Types: `string` (the default), `number`, `integer`, `boolean`, `date` (as
  2026-11-27) and `list` (of texts).
- A field the text does not give is `null`, unless it is `required`, when the model is asked again and the step fails
  if it still is not there. A field the model adds that the step does not name is dropped.
- Or `schema`: a JSON schema of your own in place of `fields` (lists of records, nested ones), checked as it is
  written.

## Summarise

```yaml
- name: digest
  summarise:
    credential: model
    text: '{{ value.messages }}'   # a text, or a list of texts
    length: short                  # short, medium, long - or your own words: 3 sentences, under 50 words
    style: bullets                 # bullets, prose - or your own words: for a customer, warmly
```

`length` and `style` are at most 200 characters each. Summarise works on text: it takes no `files` - read a file's
text with an Extract from a file step first.

What fits in one piece (`piece_size`: 12,000 characters unless set, 1,000 to 100,000) is summarised in one call. A
longer input is cut into pieces at paragraph or sentence ends, each piece noted (four at a time), the notes combined
again while they are too long for one piece, and the summary written from them. The result: `summary`, `pieces`, and
`metrics.calls`; `usage` counts every call, `transcript` is the summary's own. An input of more than 40 pieces is
refused, with what to change.

## Files: pictures, audio, video and documents

Ask AI, classify, sentiment, extract and an agent take `files`: a file of the run, or a list of them (a webhook's
upload, an e-mail's attachment, an HTTP answer, a convert step's file). They go to the model beside the prompt, in
the form its service takes. With files, classify, sentiment and extract need no `text`.

```yaml
- name: receipt
  extract:
    credential: model
    files: '{{ value.photo }}'          # or a list: ['{{ value.front }}', '{{ value.back }}']
    fields:
      - { name: total, type: number }
      - { name: shop }
      - { name: day, type: date }
- name: look
  ai:
    credential: model
    prompt: Is the parcel in this photo damaged? Answer yes or no, then why.
    files: '{{ steps.download.body }}'
```

| A file that is | goes to the model |
|---|---|
| a picture (PNG, JPEG, WebP, GIF; HEIC on Gemini) | as a picture, where the service takes pictures |
| audio (WAV, MP3) | as audio, where the service takes it in a conversation (OpenAI, Gemini, OpenRouter, other services in the standard's form); any other is refused, saying to transcribe it first |
| video (MP4, MPEG, MOV, WebM) | as video, only on OpenRouter, the one service here that documents taking it in its chat API |
| a PDF | whole, to OpenAI, Azure OpenAI, Anthropic and OpenRouter, which read its pages themselves; as its text to the others (a PDF with no text - a scan - is then refused) |
| text, CSV, JSON, XML, Markdown, a web page, a spreadsheet | as its text, to every service |

What each service takes is checked before anything is sent, from its own documentation (read 2026-12-04): a kind it
does not take, a picture too large (Anthropic: 7.5 MB as a file, 10 MB once encoded; Mistral AI: 10 MB) or too many
pictures (Mistral AI: 8; Groq: 5) fails the step, saying which file and why. DeepSeek and Amazon Bedrock's
OpenAI-compatible endpoint take text only. A service is known by the one the credential was made from, or by its
address; any other is taken in its API's standard form. Whether a given model reads pictures is the model's: one that
does not says so, and the step fails with its words.

- At most 20 files a call, 200,000 characters of text from them, and a run's limits on files (10 MiB a file, 32 MiB
  a run). Word files are not read yet: save one as a PDF.
- The step's result lists the files it gave (`files`: each one's name, type and size), and so does an agent's
  transcript. A test run shows the request with each file's Base64 said by its size.
- An agent gives its files with its input on every turn (each turn's request is the whole conversation).

## A fallback model

`fallback` names another model, or up to three, asked in order when the step's own fails for its own reasons: it
cannot be reached, it is busy or down (429, a 5xx, a timeout), it turns the key or the model away (401, 403, 404), or
it refuses to answer (a content filter). An answer the step finds wrong does not, nor a request the step got wrong (a
400): those fail the step as before. Each fallback is a credential - any service - and, when not the credential's
own, its model:

```yaml
- name: answer
  ai:
    credential: main-model
    prompt: '{{ value.question }}'
    fallback:
      - { credential: second-model, model: small-2 }
      - local-model                     # the credential's own model
```

Ask AI, classify, sentiment, extract, summarise and an agent take it. The step's record says which answered and why
the one before did not (`metrics.fallback`; an agent's `fallback`, each time one took over). An agent's fallback,
once it answers, keeps the turns after; a step's later calls (a repair turn, a summary's pieces) go to the model that
answered.

## Transcribe audio, make a picture, read a text aloud

Three steps ask a model for something other than an answer. Each takes an `ai` credential and names its `model`
(the credential's own model is the one it talks to); each goes to the credential's service the way that service's
own documentation says (read 2026-12-04), and a service that documents no way to do it is refused before anything is
sent, saying which services do.

```yaml
- name: words
  transcribe:
    credential: model
    file: '{{ value.recording }}'      # an audio or video file of the run
    model: gpt-transcribe
    language: en                       # optional: helps the model
    prompt: Box Co, Anne Lee           # optional: words and names it may hear
    timestamps: segments               # optional: segments or words
- name: cover
  make_image:
    credential: model
    model: gpt-image-2.5-flare
    prompt: 'A watercolour of {{ value.product }} on a kitchen table'
    size: 1024x1024                    # optional, as the service names sizes (Together AI's stay its default); quality too
    count: 2                           # 1 to 4
    name: cover                        # the files: cover-1.png, cover-2.png
- name: voice
  speak:
    credential: model
    model: gpt-4o-mini-tts
    voice: marin
    text: '{{ steps.reply.text }}'
    instructions: Warm and unhurried   # optional, where the service takes them
    format: mp3                        # mp3 (the default), wav, opus, aac, flac or pcm
```

| Step | Services | Its result |
|---|---|---|
| `transcribe` | OpenAI, Azure OpenAI, Groq, Together AI and servers of your own (the standard `/audio/transcriptions`, the file sent as a form's part); Mistral AI (its own timestamps field); Google Gemini (asked through its chat API to write the words down: WAV and MP3, no timestamps) | `text`, and `language`, `duration`, `segments` (each `start`, `end`, `text`, and `speaker` when the model tells speakers apart) and `words` when the service gives them; the recording's `file` (name, type, size) |
| `make_image` | OpenAI, Azure OpenAI, Google Gemini, xAI, Together AI and servers of your own (the standard `/images/generations`); each picture read whether it comes as Base64 or at an address | `file` (the first) and `files`, each a file of the run, its type known from its bytes; `revised_prompts` when the model rewrote the description |
| `speak` | OpenAI, Azure OpenAI, Groq and servers of your own (the standard `/audio/speech`); Mistral AI (its voice named `voice_id`, its audio sent back as Base64) | `file`: the audio, a file of the run (`speech.mp3` unless `name` and `format` say otherwise) |

Anthropic, DeepSeek, Amazon Bedrock's OpenAI-compatible endpoint and OpenRouter do none of the three through an API
these steps use; xAI makes pictures but does not transcribe or speak; Groq and Mistral AI do not make pictures;
Gemini does not speak through its OpenAI-compatible API.

The model names above are the ones each service's own page gave on 2026-12-04 - others: Groq's
`whisper-large-v3-turbo` and `canopylabs/orpheus-v1-english`, Mistral AI's `voxtral-mini-latest`, Gemini's
`gemini-2.5-flash-image`, xAI's `grok-imagine-image-2.0`. Services rename and retire models: OpenAI says its speech
models (`gpt-4o-mini-tts`, `tts-1`, `tts-1-hd`) shut down on 2027-01-06, and its transcription models other than
`gpt-transcribe` on 2027-02-26. Whether a model takes timestamps, a language or instructions is the model's: one that
does not answers so, and the step fails with its words.

- A recording, a picture and an audio file are a run's files: at most 10 MiB each, 20 made in a run.
- A picture's description is at most 32,000 characters; a text read aloud at most 10,000 (split a longer one with
  Split text and speak each piece).
- A test run shows each request - a recording by its size - and sends nothing. `transcribe` gives stand-in words and
  `speak` a stand-in file (a few words, not sound), so the steps after them are tried too.
- Video is not made: OpenAI's Videos API was shut down on 2026-09-24, and Gemini's video models are not offered
  through its OpenAI-compatible API.

## What is masked before a model is asked

Masking replaces values that have a recognisable shape. It does not know who a text is about: a person's name, a
postal address and the contents of a file reach the model as they are ([what is not masked](#what-is-not-masked),
and how to keep those out).

Before a request leaves for a model, the personal data and secrets in it that have such a shape are found and each
is replaced by a numbered placeholder: `ann.lee@mail.example` becomes `[email 1]`, a second address `[email 2]`, an API key
`[secret 1]`. The same value has the same placeholder wherever it is in the request, so the model can still tell two
people apart and say which one it means. When the answer comes back, each placeholder the model wrote is replaced by
its value again - in its text, and in the arguments of the tools an agent calls - so the step's result, and what a
tool is given, has the real values. A placeholder the model made up is left as it wrote it in its text.

A request that offers tools - an agent's turn - and had something masked also tells the model what the placeholders
are, after the instructions: that each stands for a real value, and is written as it is where one is needed, in a
tool's arguments above all. Without it, models took `[email 1]` for a blank to fill in and asked the customer for the
address instead of looking it up with it.

A tool is never given a placeholder as if it were a value. A model may write one another way as a tool's argument -
`email 1`, `<email 1>`, `[email_1]` for `[email 1]`: when the whole argument is one, and names a value that request
masked, it is that value, and the tool is given it. Words inside a longer text are not read so, nor is the answer's
own text. When an agent's model calls a tool with a placeholder it made up (`[email 7]`), the tool is not run: the
call is answered "the tool was not run", saying which argument and how a masked value is written, and the model may
call again. The refused call is in the step's record with its `error`, as a call refused for its schema is. Words
that only look alike and name no masked value - a column called `phone 2` where one phone number was masked - are
passed as they are.

It is done for each request OpenDuct sends a model as JSON, with no setting and no model of its own: the AI steps,
every turn of an agent (what it asked its tools and what they returned among it, whatever the fields are called), a chat's answer as it is streamed, a guard's topics, retrieval (the question, the
passages, the texts embedded, the reranking), computer use, a picture's description and a text read aloud.

- **What is found**: what a guard finds ([below](#guard-a-text)) - e-mail addresses, phone numbers, payment cards
  (that pass the Luhn check and are not a decimal number's digits, as `0.02702702702702703`'s are), IBANs (that pass theirs), IP addresses, national id numbers of the kinds listed there
  (that pass their checks), keys and tokens of the well-known services' shapes, JSON web tokens, private keys,
  bearer and basic credentials, and passwords in links or beside their names. Nothing else is found.
- **What is kept**: the values and their placeholders are held in memory for that one call, and let go when its
  answer is back. They are never written down, logged, or put in a run's record. A step's record says only how many
  of each kind its calls masked - `masked: {email: 2, secret: 1}`, added up over its calls (a value sent in three
  calls counts three times). A run that waits for a person keeps those counts for the steps before the wait.
- <a id="what-is-not-masked"></a>**What is not masked**: a person's name, a postal address, a date of birth, an
  account or customer number, a password or a key with no shape listed above, and anything a text says about someone
  in plain words - none has a shape to find. Nor is what is inside a file given to a model (a picture, a recording, a
  PDF: its bytes go as they are, and so does a recording sent to be transcribed), nor a request's own settings where
  the request's format puts them - the model's name, tools' names and schemas, ids. A text read aloud has no answer
  to put values back in: `speak` reads `[email 1]` out as it is. An app's action is sent as its app defines it, an AI
  service's app among them (what such a service keeps, indexes or translates must be the real text): a guard step
  before it masks what it is given.
- **To keep the rest out**: give the step only the fields the model needs (`{{ order.items }}`, not the whole
  order); put a [guard step](#guard-a-text) before it with your own words and patterns, which stops or masks what
  they match; give a model no file that holds what it must not see; or use a model on your own machines
  (Ollama, LM Studio: [services](#services)), where nothing leaves.
- **A test run** shows the request as the model would be sent it: with its placeholders.
- **Turned off** for a whole installation - its models are its own, on its own machines, say - by starting it with
  `openduct start --model-calls-unmasked` (or `OPENDUCT_MODEL_CALLS_UNMASKED=true`). Every workflow's models are then
  sent the text as it is. It is never a workflow's own choice.

## Guard a text

The `guard` step (*Guard a text*) checks a text before it goes on - to a model, to a person, out of the workflow.
Personal data and secret keys are found by their shapes and masked; words, patterns, links, topics and a JSON
shape refuse the text:

```yaml
- name: checked
  guard:
    text: "{{ value.message }}"
    mask: personal                       # or all (with secrets), or a list: email, phone, card, iban, ip, national_id, secret
    refuse:
      found: [secret]                    # kinds that refuse the text when found at all
      words: [wire transfer, gift cards] # words or phrases, any case
      patterns: ['\bORD-\d{6}\b']
      links: { allow: [shop.example] }   # a link to any other host refuses it; links: true - any link
      topics: [politics, medical advice] # judged by a model
      json: { schema: { type: object, required: [order] } }   # or json: true
    credential: model                    # the model that judges topics; model: picks another of its models
    stop: false                          # true: a refused text fails the step
- name: answer
  if:
    when: "steps.checked.passed"
    then:
      - ai: { credential: model, prompt: "{{ steps.checked.text }}" }
```

- **What it gives**: `text` (masked), `passed`, `refused` (each `{check, why}`), `found` (each `{kind, start,
  end}`: where, never the value) and `masked` (how many).
- **Found without a model**: e-mail addresses; phone numbers - 8 to 15 digits after a `+` or with spaces, dashes,
  dots or brackets between their groups (a bare run of digits, a date and time, an id that starts with a year, an
  amount or an order's `#1001` is left alone); payment card numbers that pass the Luhn check (not a decimal number's digits); IBANs that pass their mod-97 check; IP addresses; national
  id numbers that pass their own checks (a US Social Security number written `123-45-6789`, a Brazilian CPF, an
  Indian Aadhaar number, a Spanish DNI or NIE); and secrets - keys by the shapes services give them (OpenAI,
  Anthropic, Stripe, AWS, GitHub, GitLab, Slack, Google, SendGrid, Hugging Face, Shopify, npm and more), private key
  blocks, JSON web tokens, bearer and basic credentials, passwords in links (`https://user:password@host`,
  `?token=...`) and beside their names (`password: ...`, `"api_key": "..."`). A mask writes the kind in brackets:
  `[email]`, `[national id]`. Names and street addresses are not found: they have no shape.
- **Topics** are judged by a model, on the masked text - so nothing the guard masks reaches it - and only when
  nothing else refused the text. A topic may be anything a model can tell: `attempts to get around the assistant's
  instructions` catches most tries to talk a model out of its instructions.
- **An agent's guard**: `guard` on an agent step takes the same settings (but `text` and `stop`) and checks the
  agent's input before the model reads it - masked, or, refused, answered with its `refusal` (`I can't help with
  that.` unless it says) without asking the model - and its answer before it is given: masked, or replaced by the
  refusal. Its topics are judged by the agent's own model unless the guard names a credential. The record says what
  each check found under `guard`. With `tool_results: true` it checks each of the agent's tool results too, before
  the model reads it, by its mask and refuse rules (not its topics or `json`: no model is asked); `tool_results:
  {mask, refuse}` gives results rules of their own, and `guard: {tool_results: {...}}` checks results alone
  ([AI agents](studio/ai-agents.md)).
- **Bounds**: a text of at most 512 KiB; at most 200 words, hosts and topics, 20 patterns of 500 characters each,
  each compiled when the workflow is read. A test run judges no topic, and says so.

## Limits

- One model call is given at most 200,000 characters of text.
- Categories and labels: at most 50; extract's fields: at most 100.
- One repair turn per call; summarise makes at most 40 piece calls, and a few more to combine their notes.
- A step's result, as any step's, is at most 4 MiB.

## Services

An AI credential starts from one of these, and any service that speaks the chat completions API (or the messages
API) works too, with its address:

OpenAI, Anthropic, Google Gemini, Mistral AI, Groq, OpenRouter, Together AI, Azure OpenAI, Amazon Bedrock, DeepSeek,
xAI, and on this machine Ollama and LM Studio.

- **Azure OpenAI**: the address is your resource's (`https://<resource>.openai.azure.com/openai/v1`), the key goes in
  the `api-key` header, and a step's model is your deployment's name.
- **Amazon Bedrock**: its OpenAI-compatible endpoint in your region
  (`https://bedrock-runtime.<region>.amazonaws.com/openai/v1`) with a Bedrock API key. It lists no models, so a step
  names its model (as `openai.gpt-oss-120b-1:0`).
- **Google Vertex AI** is not one of them: its compatible endpoint signs in with a token that lasts an hour, not a key
  a credential keeps. Gemini models are reached with a Gemini API key instead.
