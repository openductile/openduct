# AssemblyAI

Speech-to-text with [AssemblyAI](https://www.assemblyai.com): audio and video at an address sent for
transcription, and transcripts looked up, listed and deleted.

## Source

Written by hand from AssemblyAI's API reference for pre-recorded audio, read on 2026-12-19: Transcribe audio at
<https://www.assemblyai.com/docs/api-reference/transcripts/submit>, Get a transcript at
<https://www.assemblyai.com/docs/api-reference/transcripts/get>, List transcripts at
<https://www.assemblyai.com/docs/api-reference/transcripts/list> and Delete a transcript at
<https://www.assemblyai.com/docs/api-reference/transcripts/delete> (each carries the OpenAPI description
"AssemblyAI API" 1.3.4), and the documentation's index at <https://www.assemblyai.com/docs/llms.txt>. Labels and
descriptions are our own words.

## Signing in

Make an API key in the AssemblyAI dashboard, under **API Keys**. It is sent as the `Authorization` header's whole
value, with nothing before it.

## Actions

- **Start a transcription** (`transcribe`): `audio_url` is required. AssemblyAI answers at once with the
  transcript's `id` and a status of `queued` or `processing`; the text comes later. Either give `webhook_url`
  (AssemblyAI tells that address when the transcript is ready) or look the transcript up after a wait. The
  default action.
- **Look up a transcript** (`get_transcript`): the status and, once `completed`, the text, words, speakers and
  confidence. A transcript that failed is given with `status: error` and its `error`; the step does not fail.
- **List transcripts** (`list_transcripts`): newest first, by status or the date made. With `limit`, one page of
  at most that many (1 to 200); without, every page going back in time, 100 at a time, up to 1,000. What Check
  asks.
- **Delete a transcript** (`delete_transcript`).

## Limits

- AssemblyAI's EU server (`api.eu.assemblyai.com`) is not reached: transcripts are made and read on
  `api.assemblyai.com`.
- Uploading a file, sentences, paragraphs, subtitles, word search, redacted audio, the other options of a
  transcription (PII redaction, summaries, chapters, sentiment, translation), streaming, the synchronous and
  dictation APIs, text-to-speech and the LLM Gateway are not done.
- The summary and question actions this app first had asked LeMUR, which AssemblyAI's documentation no longer
  lists; they were removed.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (the list over two pages, following the address of the older page)
and a refusal (401, the reference's own example), with made-up data shaped as the reference's schemas.

```sh
openduct app check apps/assemblyai --bar 80
openduct app test apps/assemblyai
```
