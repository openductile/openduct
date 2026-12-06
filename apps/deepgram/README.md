# Deepgram

Speech turned into text by [Deepgram](https://deepgram.com): a voice note, a call or a meeting's recording, written out
with punctuation and paragraphs, in the language given or the one Deepgram hears, and who spoke when if asked.

Written by hand from Deepgram's pre-recorded audio reference,
<https://developers.deepgram.com/reference/speech-to-text/listen-pre-recorded> (read 2026-12-03).

## Signing in

- **An API key** (`deepgram`): from the Deepgram console, **API Keys**, sent as `Authorization: Token <key>`. Set the
  region to `eu` to send audio to Deepgram's EU endpoint (`api.eu.deepgram.com`) instead of the US one.

## Actions

- **Turn a recording into text** (`transcribe_file`, the default): a run's audio file, its bytes sent to Deepgram.
  The file is sent with its own type unless another is given - a voice note whose server calls it
  `application/octet-stream` goes as `audio/ogg` when told. Gives `text`, `language` (when Deepgram told it),
  `seconds`, `confidence` (0 to 1) and Deepgram's `request_id`.
- **Turn a recording at an address into text** (`transcribe_url`): Deepgram fetches the recording itself.

Both use the `nova-3` model unless another is named, and say who spoke when (`Speaker 0:`) with `speakers: true`.

## Good to know

- A run's file is at most 10 MB, so a long recording is better given by its address (`transcribe_url`).
- The recorded tests cannot check the audio's bytes or type: a test run sends no file's bytes.

## Tested

Not run against a live account; tested against recorded exchanges.

```sh
openduct app check apps/deepgram
openduct app test apps/deepgram
```
