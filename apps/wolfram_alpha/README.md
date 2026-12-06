# Wolfram|Alpha

Computed answers from [Wolfram|Alpha](https://www.wolframalpha.com): math, unit and date conversions, and facts
about places, science, money, food and more - for a quick figure in a message, a check of a calculation, or facts
handed to an AI step.

Written by hand, in our own words, from Wolfram|Alpha's API references (read 2026-11-28; Wolfram's pages, no open
licence, nothing copied): the [Short Answers API](https://products.wolframalpha.com/short-answers-api/documentation),
the [Spoken Results API](https://products.wolframalpha.com/spoken-results-api/documentation), the
[LLM API](https://products.wolframalpha.com/llm-api/documentation) and the
[Full Results API](https://products.wolframalpha.com/api/documentation). Wolfram publishes no OpenAPI description.

## Signing in

- **An AppID** (`wolfram_alpha`): in the [Wolfram|Alpha Developer Portal](https://developer.wolframalpha.com), sign
  in with a Wolfram ID and, under **My Apps**, get an AppID for the kind of API to use (an AppID is made for one
  kind: make a credential for each kind used). It is sent in the address (`appid=`), as the references say.

The references write the addresses of the first, second and fourth APIs with `http://`; the app asks the same
addresses over `https://`.

## Actions

- **Get a short answer** (`short_answer`, the default): one short line as `answer`; `units` metric or imperial.
- **Get an answer as a sentence** (`spoken_answer`): a full sentence as `answer`.
- **Get a result for a language model** (`answer_for_model`): the result laid out as plain text (`text`), up to
  `maxchars` characters, with the place, units, currency and meaning (`assumption`) to take.
- **Get the full result** (`full_result`): the whole result as data - `success`, `pods` (each with its `title`, `id`
  and `subpods`, whose `plaintext` is the text), `assumptions`, `warnings` - with only the parts asked for
  (`includepodid`, `podtitle`, `podindex`, `scanner`). Parts hold text unless `format` asks for images or more.
- **List the parts of a result** (`list_result_parts`): the same request, each part a record of its own.

None changes anything, so a preview runs it for real. Each spends one of the AppID's calls.

A short or spoken answer that cannot be given is refused (501), which fails the step: the question could not be
read, has no answer short enough, or is on a subject the AppID may not ask about. A full result that was not
understood is not a failure: `success` is false and there are no parts.

## Not done

- Wolfram|Alpha's other APIs (a result as a picture, and others), and the Full Results API's `validatequery`.
- A full result's parts asked for later (`async`), sizes of pictures (`width`, `mag` ...), `sig`, and the same
  option given more than once (several `includepodid`): one value each.
- The Full Results reference shows a result as JSON only for one part. That the whole is under `queryresult`, as
  the XML it describes is, and that an error there is a record with `code` and `msg`, is our reading of it: the
  refusal recorded for it uses the reference's message with that layout, and is to be checked with a real AppID.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the references with made-up or the references' own sample answers (`tests/`): every
action, a short answer refused (501; the reference gives no words for it, so the step's words are ours), a full result's
error, and a question that is not understood.

```sh
openduct app check apps/wolfram_alpha --bar 80
openduct app test apps/wolfram_alpha
```
