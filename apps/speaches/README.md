# Speaches (faster-whisper)

Speech turned into text by [faster-whisper](https://github.com/SYSTRAN/faster-whisper) on your own
[Speaches](https://speaches.ai) server - a recording transcribed, or translated into English - and text read aloud
by its voices.

## Which server, and why

faster-whisper is a library: it has no HTTP API of its own. Speaches (`speaches-ai/speaches`, formerly
faster-whisper-server) is the documented server people run it behind: its speech-to-text is faster-whisper, its API
follows OpenAI's audio API, it publishes an API description, and it loads a model when a request names it. This app
is for that server.

## Source

Written by hand from Speaches' documentation (<https://speaches.ai>, read on 2026-12-19 from its source, `docs/` in
`speaches-ai/speaches`): Speech-to-Text at <https://speaches.ai/usage/speech-to-text/>, Text-to-Speech at
<https://speaches.ai/usage/text-to-speech/>, and the API description it publishes (`docs/openapi.json`, version
0.8.3; <https://speaches.ai/api/>). Its configuration page is made from `src/speaches/config.py` (`api_key`), and
the key's check and its refusals are in `src/speaches/dependencies.py`; the health answer is in
`src/speaches/routers/misc.py`. Labels and descriptions are our own words.

## Signing in

Give the server's address (`http://localhost:8000` by default). The server asks for no key unless its `API_KEY`
setting is set; then give that key: it is sent as `Authorization: Bearer ...`; with no key, nothing is sent.
`/health` asks for no key.

Download a model before it is used (`uvx speaches-cli model download Systran/faster-distil-whisper-small.en`, or the
server's own page); **List the server's models** shows what it has.

## Actions

- **Transcribe a recording** (`transcribe`): a run's file and a model; `text`, and with `verbose_json` also
  `language`, `duration` and `segments`.
- **Translate a recording into English** (`translate`).
- **Read text aloud** (`speak`): the audio as a file of the run. The server's answer names no file, so the file is
  named `speech`, with the audio's type.
- **List the server's models** (`list_models`, what Check asks), **List models it can download** (`list_registry`),
  **Models in memory now** (`list_loaded`), **Is the server up** (`health`).

## Not done

- Transcription streamed as it is heard, the `text`, `srt` and `vtt` answers, word times
  (`timestamp_granularities`), the realtime API, voice chat (`/v1/chat/completions`), speaker embedding, voice
  activity and diarization.
- Downloading, deleting, loading and unloading a model: the API description gives no answer for them.
- A recording larger than a run's files may be (10 MB).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges only (added 2026-12-19): `tests/`, with made-up data in the shapes the API description gives - a
transcription, one with its segments, a translation, speech as a file, the models, the registry, the models in
memory, the health answer, and a wrong key's refusal (403, the words of its code).

```sh
openduct app check apps/speaches --bar 80
openduct app test apps/speaches
```
