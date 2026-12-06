# ElevenLabs

Text read aloud in a natural voice with [ElevenLabs](https://elevenlabs.io) - an article, a message, a product
description - kept as an MP3 (or another audio file) of the run for the steps after it; its voices and models, and how
many characters are left this month.

## Source

Written by hand from ElevenLabs' API reference, read on 2026-12-04: Authentication
(<https://elevenlabs.io/docs/api-reference/authentication>, the `xi-api-key` header), Create speech
(<https://elevenlabs.io/docs/api-reference/text-to-speech/convert>), Search voices (`GET /v2/voices`), List models
(`GET /v1/models`), Get user subscription (`GET /v1/user/subscription`) and the 422 refusal `{detail: [{loc, msg,
type}]}`. Labels and descriptions are our own words.

## Signing in

**An API key**: in ElevenLabs, **Developers** → **API Keys** → **Create**. A key can be limited to some endpoints and
given a credit quota: allow **Text to Speech**, and **Voices** and **Models** read for the lists. It is sent in the
`xi-api-key` header.

## Actions

- **Read text aloud** (`text_to_speech`): the text in the voice chosen, with the model (`eleven_multilingual_v2` by
  default), the format (`mp3_44100_128` by default; `wav_44100`, `pcm_16000` ...), the language for models that take
  one, the voice's settings (stability, similarity, style, speed), a seed, and the text before and after for a natural
  flow when a long text is read in pieces. The answer is kept as a file of the run, named after the voice: give it a
  name of your own where the next step takes one. A request may take two minutes. Each model takes at most so many
  characters a request (10,000 for `eleven_multilingual_v2`): cut longer text into pieces.
- **Find voices** (`list_voices`): by words in their name, description or labels, and by category; each voice's
  `voice_id`, `name`, `category`, `labels` and a preview.
- **List models** (`list_models`): each model's `model_id`, languages and `maximum_text_length_per_request`.
- **Characters left this month** (`get_subscription`): `character_count` used of `character_limit`, and when it starts
  again (`next_character_count_reset_unix`).

## Not done

- Speech to text, voice cloning, sound effects, dubbing and the conversational agents: uploads (multipart) and live
  connections an app file does not make.
- ElevenLabs' data-residency addresses: the app reaches `api.elevenlabs.io` only.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a post read aloud as an MP3, a
German greeting as a WAV with another model, voices found by a word, the models, the characters left, and a refusal for
a setting out of range.

```sh
openduct app check apps/elevenlabs --bar 80
openduct app test apps/elevenlabs
```
