# Humantic AI

Personality insights from [Humantic AI](https://humantic.ai): from a person's LinkedIn address, their email, or
something they wrote, a profile with DISC and Big Five scores and, for sales or hiring, how to talk and write to
them.

Hosts, paths and fields come from Humantic AI's own API reference, <https://api.humantic.ai/> ("Data APIs",
version 1.0), with the code samples and sample responses it links (read 2026-11-28). It states no licence, so its
wording is not reused: the labels and descriptions here are our own. Written by hand.

## Signing in

- **An API key** (`humantic_ai`): from <https://api.humantic.ai/>, **Get Your API Key** (a trial key by business
  email). It goes on each request as the `apikey` query parameter.

## Actions

- **Start an analysis of a person** (`create_analysis`): from a LinkedIn profile address or an email. Humantic AI
  takes about 30 to 45 seconds; a workflow waits, then reads it.
- **Start an analysis of a text** (`analyze_text`): from 300 words or more that a person wrote, under an id of your
  own; sent under the id of an analysis made before, the text adds to it.
- **Get an analysis** (`get_analysis`): the profile, with advice for `sales` or `hiring`. While Humantic AI is still
  at work `metadata.analysis_status` is `IN_PROGRESS` (ask again after 15 seconds); `INSUFFICIENT_DATA` when there
  was too little to go on.

Humantic AI counts each person once a month against the plan, however often they are read, and blocks a key that
asks too fast (more than 30 analyses started, or 100 read, in two minutes).

## Not done

- Analysing a document (a PDF or Word resume): it is uploaded as a multipart form, which an app's request does not
  send yet.
- The reference describes no webhooks and no list to ask for new items, so there is no trigger.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the reference's sample requests and responses (`tests/`), with made-up people on reserved
domains. The reference lists a failure's status code under `metadata` (55 for a key it does not know, 403 for an
analysis the plan does not allow) and gives no wording or sample for one, so the recorded refusals hold the code alone.

```sh
openduct app check apps/humantic_ai
openduct app test apps/humantic_ai
```
