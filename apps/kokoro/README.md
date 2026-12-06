# Kokoro TTS

Text read aloud by your own [Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI) server, which runs the
open-weight Kokoro text-to-speech model: the audio as a file of the run, or kept on the server with a link a
speaker, smart home or phone can play it from.

Kokoro-FastAPI speaks OpenAI's speech API, but the engine's AI steps (**Ask AI**, **AI agent**) cover chat, not
speech - so this app is what reads text aloud. Nothing goes to an outside service: the text goes only to your server.

## Source

Written by hand from Kokoro-FastAPI's documentation at release v0.10.0 (its README, read 2026-12-04). The README
names the OpenAPI page each instance serves at `/docs`; it is generated from the code, which was read for each
request and answer: `api/src/routers/openai_compatible.py`, `api/src/structures/schemas.py` and
`api/src/core/auth.py`. Labels are our own words.

## Signing in

- **Address**: your server's, port 8880 by default (`http://kokoro.home.example:8880`). OpenDuct needs
  `--allow-private-network` for one on your own network.
- **API key**: only when the server is started with `API_KEYS` - one of them, sent as a bearer token. Without it set,
  every request passes.

## Actions

- **Read text aloud** (`speak`, the default): the audio as a file of the run - `speech.mp3`, or `wav`, `opus`,
  `flac`, `aac`, `pcm` - for the steps after it to attach, upload or send. `voice` is a voice's name (`af_heart`,
  `bm_george`; two joined with `+` are mixed), `speed` 0.25 to 4, `lang_code` a language other than the voice's own.
- **Read text aloud, as a link** (`speak_to_link`): the audio kept on the server, and `path` - the address to play it
  from, after the server's own address (`http://kokoro.home.example:8880` + `path`). The server keeps such files for
  an hour and only its three newest by default (`MAX_TEMP_DIR_AGE_HOURS`, `MAX_TEMP_DIR_COUNT`), so play it at once.
  Whatever plays it must reach the Kokoro server.
- **List voices** (`list_voices`): the voice names, with the grades the model's makers gave those they graded.

## Not done

- Streaming, word timings, captioned speech and the voice-agent sockets: a run needs the whole file.
- Mixing and saving new voices, and phonemes: server settings, not everyday steps.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - MP3 and WAV files made, a link
made, the voices listed, an unknown voice refused and a wrong key refused.

```sh
openduct app check apps/kokoro --bar 80
openduct app test apps/kokoro
```
