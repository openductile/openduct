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
`top_p`, `max_tokens` and `stop`, beside `credential` and `model`. Embed text takes `input`, a `model` - the
credential's embedding model when left out - and `dimensions` ([embed text](#embed-text)). Agents, memory, documents and computer use are steps of their own:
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

### Numbers and dates as written

A model that reads `1.250,00` as 1.25, or `03/04/2026` the wrong way round, gives a number or a date that looks
right. With `as_written: true` on a `number`, `integer` or `date` field, the model only copies the text as printed,
and the step reads it.

```yaml
- name: invoice
  extract:
    credential: model
    text: '{{ steps.page.text }}'
    fields:
      - { name: total, type: number, as_written: true }
      - { name: issued, type: date, as_written: true }
    # number_style: "1.234,56"   # or a language, as de-DE; without it, found from the text
    # date_order: day_first      # or month_first; without it, found from the text
# steps.invoice.json.total is 1250, steps.invoice.raw.total is "1.250,00"
```

- **How it is read:** in `number_style` and `date_order` when the step gives them; otherwise in those the text's
  own numbers and dates show (the formulas `number_style` and `date_order`). When the
  text does not settle it, a value is read only if it reads one way: `1.250,00` and `25/04/2026` do, `1.250` and
  `03/04/2026` do not. A date written year first (`2026-04-03`) is taken as it is.
- **The result:** `json` holds each value read (a date as `2026-04-03`); `raw` holds each as printed; `read_as`
  says the style and order used and whether they came from the step or the text; `unread` lists each field that
  could not be read for sure - `{field, raw, why}` - whose value in `json` is null. Nothing is guessed: send a
  result with anything in `unread` to a person.
- It is for each field to ask for: fields without it are read by the model, as before. With files and no `text`,
  there is no text to find the style in: give `number_style` and `date_order`.

### Where each value came from

A model asked to read an invoice can invent a row so that the numbers add up, fill in an amount the page leaves
blank, take the buyer for the supplier, or give an amount a thousand times too small. With `sources: true` each
value carries the exact words it was read from, and the step itself looks for those words in the text.

```yaml
- name: invoice
  extract:
    credential: model
    text: '{{ steps.page.text }}'
    sources: true
    unsupported: review        # review (the default), fail or keep
    fields:
      - supplier
      - { name: total, type: number }
      - { name: tax, type: number, derived: true }   # worked out, not printed: no quote expected
# steps.invoice.sources.total: { quote: "Gesamt 1.487,50 EUR", line: 10, at: 188, found: true, matches: true }
# steps.invoice.unsupported: []      steps.invoice.needs_review: false      steps.invoice.calculated: ["tax"]
```

- **What the model is asked:** beside its values, the shortest exact quote from the text for each one - for each
  field, and for each field of each record in a list. The step adds this to what it asks; the fields or the schema
  are written as before, and `json` is the values alone, as before.
- **What the step checks,** for every value that is not null:
  - the quote is in the text: `found`, with its `line` (the first is 1) and `at` (its place in characters, the
    first 0). It is looked for as it is, then with each run of spaces and line breaks taken as one space. Nothing
    looser: a near match would let invented words pass. A quote longer than 300 characters is not taken.
  - the value is in the quote: `matches`. A number is among the numbers the quote writes, read the way the
    document writes numbers (`number_style`, or found from the text: see above); a date is the quote's date, in
    the document's order, or - the month written as a word - has its day and its year; a text is in the quote,
    capitals and spaces aside; every item of a list is. A yes or no has nothing to compare: its quote must be found.
- **`unsupported`** names each value that failed either check, as `total` or `lines[2].amount`; its entry in
  `sources` says `why`. What that does is the step's `unsupported` setting: `review` - the step succeeds with
  `needs_review: true`, for a route to a person; `fail` - the step fails, as an answer that misses its schema does,
  so `on_error` takes it; `keep` - reported only.
- **`calculated`** names the fields marked `derived: true` (in a schema of your own, `x-derived: true` on the
  property): a tax worked out from a rate, a total the model added up. No quote is asked for them, so a sheet can
  say "calculated, not on the document".
- **With files:** the text of a PDF that has one, of a web page, a spreadsheet or a text file is read by the step
  and the quotes are looked for in it, beside the step's `text` when it has one. A picture or a scanned PDF has no
  text: give the text read from it elsewhere as `text` beside `files`; without it `found` is empty, not false, the
  result says so in `sources_note`, and only `matches` is checked.
- On an `ai` step with a `schema`, `sources: true` does the same, looking in the prompt and the files' text.
- The quotes come from the text the model was already given: nothing more is sent anywhere, and `sources` is kept
  or not kept as `json` is. Asking for quotes about doubles what the model writes, and so what its answer costs.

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

## Embed text

The embed step asks the credential's embedding model (its `embedding_model`, or the step's `model`) for the vector of
a text - `embedding`, a list of numbers - or of a list of texts, `embeddings`, one for each in the same order; with
`dimensions` (how many numbers each has), `usage` and `metrics`. A vector is kept in a data table's vector column and
searched there by meaning ([search by meaning](studio/data-tables.md#search-by-meaning)), or kept in a vector
database ([documents](studio/documents.md)).

```yaml
- name: vector
  embed: { credential: model, input: '{{ value.text }}', dimensions: 512 }
```

**`dimensions`** asks for shorter vectors than the model's own (a whole number from 1 to 4,096; left out, the model's
own length): fewer numbers to keep and compare, for a little less precision. It is sent as the OpenAI embeddings API's
`dimensions`, which not every service or model takes. What each service's own pages said, read on 2026-12-13:

- **OpenAI** takes it for text-embedding-3 and later models, whose own lengths are 1,536 (small) and 3,072 (large)
  ([the API reference](https://developers.openai.com/api/reference/resources/embeddings/methods/create),
  [the embeddings guide](https://developers.openai.com/api/docs/guides/embeddings)).
- **OpenRouter** takes it ([its embeddings API](https://openrouter.ai/docs/api-reference/embeddings)), for the models
  that do; its page does not say which.
- **Ollama** lists it among the fields its OpenAI-compatible `/v1/embeddings` takes
  ([its compatibility page](https://docs.ollama.com/api/openai-compatibility)).
- **Google Gemini**'s OpenAI-compatible page shows no `dimensions`; its own API's word for it is
  `output_dimensionality`, and its models give 3,072 numbers unless asked
  ([OpenAI compatibility](https://ai.google.dev/gemini-api/docs/openai),
  [embeddings](https://ai.google.dev/gemini-api/docs/embeddings)). Leave `dimensions` out with it.
- **Mistral**'s mistral-embed gives 1,024 numbers ([its embeddings page](https://docs.mistral.ai/api/endpoint/embeddings)):
  leave `dimensions` out.

A data table's vector column takes only vectors of one length, so every vector kept in it, and every question
searched with, is made with the same model and the same `dimensions`.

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
- A test run shows each request - a recording by its size - and sends nothing. `transcribe` gives stand-in words,
  `speak` a stand-in file (a few words, not sound) and `make_image` a stand-in picture for each one asked for (one
  transparent dot, named as a real run names it), so the steps after them are tried too.
- A video is made by its own step, which waits for it: [make a video](#make-a-video).

## Make a video

`make_video` asks a model for a video - from a description, a picture to start from, or both, and a picture to end
on - and gives it as a file of the run. It takes an `ai` credential of a service whose own API documents making
videos, and goes to it the way that service's documentation says (read 2026-12-13):

```yaml
- name: clip
  make_video:
    credential: gemini
    model: gemini-omni-1.2-flash
    prompt: 'A slow turn of {{ value.product }} on a stand, soft studio light, no text on screen'
    image: '{{ steps.photo.file }}'    # optional: a picture of the run, the first frame
    last_image: '{{ steps.back.file }}' # optional: the last frame (Gemini: with image)
    aspect_ratio: '9:16'               # optional, as the service names them
    resolution: 1080p                  # optional
    duration: 8                        # optional: seconds
    name: jacket                       # the file: jacket.mp4
    timeout: 20m                       # optional: how long to wait for it (10m unless it says; 1h at most)
```

| Service | Models (each service's page, 2026-12-13) | Settings it takes |
|---|---|---|
| Google Gemini | Gemini Omni Flash, `gemini-omni-1.2-flash`, through the Gemini API's Interactions API | `aspect_ratio` 16:9 or 9:16; `resolution` 360p, 720p, 1080p or 4k; `duration` 3 to 15 seconds (3 to 10 with a last frame); pictures PNG, JPEG, WebP, HEIC or HEIF; always with sound |
| xAI | Grok Imagine: `grok-imagine-video-1.5`, `grok-imagine-video-1.5-lite`, `grok-imagine-video` | `aspect_ratio` 1:1, 16:9, 9:16, 4:3, 3:4, 3:2, 2:3, 21:9 or 5:2; `resolution` 480p, 720p or 1080p; `duration` 1 to 15 seconds; pictures PNG, JPEG or WebP; `audio: false` for a silent video |

Its result: `file`, the video (its type known from its bytes), `id` (the service's job), `status` (`done`), `model`,
and `usage` and `duration` when the service gives them. A setting the service does not take is refused as the
workflow is read or before anything is sent, saying what it takes; neither service takes a `negative_prompt` - say
what to leave out in the description itself. Any other service is refused before anything is sent, saying which
services make videos: OpenAI's Videos API was shut down on 2026-09-24, Veo's previews in the Gemini API were shut
down on 2026-10-22 for Gemini Omni Flash, and the others document no video in an API this step uses. Veo, Runway's
models and many more are reached through the [Runway](../apps/runway/README.md),
[Replicate](../apps/replicate/README.md) and [fal](../apps/fal/README.md) apps.

**Waiting for it.** A video takes a minute or several. The step asks for it, then checks the job every 5 seconds - as
both services' own examples do - until it is made, fails (the step fails with the service's words), or `timeout`
passes; then the job is cancelled where the service has a way to (Gemini; xAI documents none, and the step says the
video may still be made and charged). A workflow's own run checks in the step for its first 30 seconds, then waits on
the log - not in memory, its worker free for other runs - and is taken up again every 30 seconds for one check; the
job's id is kept with the run, so a restart checks the same job rather than asking for, and paying for, another. A run
that cannot wait on the log - a step in a parallel step's branch, a workflow run as an agent's tool, one run by hand in
the editor, a workflow started by a topic without `may_wait` - checks in the step, for at most 10 minutes. The step is not retried unless it says so: each try would ask for, and pay
for, another video.

- A video is a run's file: at most 10 MiB. Gemini gives its video in its answer as Base64, so one larger than about
  7.5 MB is refused, saying so: ask for a lower resolution or a shorter video. xAI's video is read from the temporary
  address xAI gives, at once.
- A picture to start or end on is a run's file of a type the service takes, sent with the request as Base64.
- Preview and a test run do not ask for a video (each would be paid for): they show the request, and give a stand-in
  file, `<name>.mp4`, so the steps after are tried too.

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

## When an AI step gets stuck

A step that asks a model - Ask AI, classify, sentiment, extract, summarise, triage, an agent - can fail, or give an
answer no one can use. Each case below says what is seen, why, and what to do, and what to look at first in the
step's record: its `transcript` (every message sent and the model's answers), `metrics.repairs` (1 when the model was
asked again) and `usage` (the tokens in and out).

### The answer misses its schema twice

**Seen:** the step fails with "the model's answer does not meet the schema, even asked again", and what was wrong
(`$.amount: number or null, not a text`); an agent's, with "the agent's answer is not the JSON asked for".
**Why:** the model was asked once more, told what was wrong, and missed again ([answers held to a
schema](#answers-held-to-a-schema)). An answer cut off at `max_tokens` misses its schema too, and the error says so;
an answer that is no JSON at all is often a refusal (below). **Look first at** the `transcript`: the two answers, and
what the model was told between them. **What to do:** say in the instruction what each field holds and when it is
null; loosen the schema where it asks more than the task does (a `pattern`, an `enum` the text does not use); raise
`max_tokens` when the answer was cut off; try another model on kept cases.

### The answer is valid but no use

**Seen:** the step ends well, but its answer is vague, puts a value in the wrong field, or picks the same category
for everything. **Why:** the schema checks the shape of the answer, never whether it is right. **Look first at** the
`transcript`: what the model was given. A field it fills wrongly is often one the instruction never named.
**What to do:** a clearer instruction, with what each field is for and an example; categories each with a description
of what belongs in it; and a kept case for each answer that was wrong, so a change is checked against them before it
is saved.

### The model refuses

**Seen:** the step fails with "the model gave no text", or a schema step's two answers are no JSON; with a fallback,
`metrics.fallback` says "it refused to answer". **Why:** the service's content filter, or the model itself, turned
the request down. **Look first at** the `transcript`, for the model's own words, and at what the step sent it.
**What to do:** say what the task is for in the instruction; send only the part of the text the task needs; give the
step a [fallback model](#a-fallback-model), which is asked when the first refuses.

### A time or cost limit stops it

**Seen:** "(timeout)", "no answer in time", "(max_total_tokens)", "(max_cost)", "budget.per_run" or
"budget.per_day", or "the model reached max_tokens (...) before it wrote any of its answer". **Why:** the step, or the
workflow's budget, said how much it may take, and it reached that. **Look first at** `usage`: how many tokens went
in, and how many came out. **What to do:** send less (a shorter text, fewer files, an agent's tools that answer with
less); raise the limit where the task needs it ([limits](#limits), an agent's in
[AI agents](studio/ai-agents.md), the budget in [what models cost](studio/cost.md#holding-what-models-cost-to-a-most));
or a faster or cheaper model, tried on kept cases first.

### An agent runs out of turns or plans

**Seen:** "the agent did not finish in 10 turns (max_turns)", or "the agent may make no new plan ...
(plan.replans: 1)". **Why:** the agent kept calling tools without coming to an answer, or its plan failed
more often than it may make a new one. **Look first at** the record's turns: the same tool called again and again
with the same arguments, a tool that fails each time, or an answer the model never gives. **What to do:** say in the
instruction when it is done and what to answer; give each tool a description of what it is for and what it gives;
fix a tool that fails; raise `max_turns` or `replans` only when the task needs more steps. An agent tried on
[its recorded turns](studio/ai-agents.md#trying-an-agent-without-a-model) shows the loop without asking a model.

### Masked values confuse the model

**Seen:** the answer speaks of `[email 1]`, or takes `[email 1]` and `[email 2]` for one person. **Why:** the values
were [masked before the model was asked](#what-is-masked-before-a-model-is-asked): the model sees each as a
placeholder. **Look first at** the step's `masked`: how many values of each kind its calls masked
(`masked: {email: 2}`). The values themselves are never kept. **What to do:** say in the instruction that a bracketed
placeholder stands for a value the step puts back; leave out of the request what the task does not need; and where
the task needs a value itself, see what masking leaves as it is ([what is not masked](#what-is-not-masked)).

### A local model is too small for the task

**Seen:** a model on this machine misses its schema, loses the thread of a long text, or gives the same answer
whatever it is given, where a larger model does not. **Why:** a small model holds less of a text at once and follows
a long instruction less well. **Look first at** `usage` against the model's context length, and at the `transcript`.
**What to do:** a shorter text (summarise in pieces), one task a step, fewer fields to extract; or a larger model as
the step's [fallback](#a-fallback-model). Run the kept cases on both before changing.

### The ways out

- **A clearer instruction**, or **a looser schema**: [answers held to a schema](#answers-held-to-a-schema).
- **A fallback model**, asked when the first is down, busy or refuses: [a fallback model](#a-fallback-model).
- **Another model, tried on kept cases** before it is chosen: `openduct workflow compare-models`
  ([the same cases, another model](studio/cases.md#the-same-cases-another-model)).
- **The failed run kept as a case** (**Keep as a case** on its page), and **replayed on the fixed version**, sending
  nothing: [keep this run as a case](studio/cases.md#keep-this-run-as-a-case) and
  [replaying a kept run](studio/cases.md#replaying-a-kept-run).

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
