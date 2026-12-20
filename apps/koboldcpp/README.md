# KoboldCpp

Text from a model running on a [KoboldCpp](https://github.com/LostRuins/koboldcpp) server of your own: a prompt
continued, a conversation answered, tokens counted, and the model loaded with its context size.

## Source

Written by hand from KoboldCpp's API description (OpenAPI, "KoboldCpp API" 2026.11.01), in the page at
<https://lite.koboldai.net/koboldcpp_api>, read on 2026-12-19. Labels and descriptions are our own words.

## Signing in

- **The server's address**, such as `https://kobold.example.com`.
- **The server's password**, only when KoboldCpp was started with `--password`. It is sent as
  `Authorization: Bearer ...`. With no password in the credential, no `Authorization` header is sent at all.

## Actions

- **Generate text** (`generate`): KoboldCpp's own format; the text is `results[0].text`.
- **Chat with the model** (`chat`) and **Complete text (OpenAI format)** (`complete`): the OpenAI formats; the
  reply is in `choices`.
- **Count tokens** (`count_tokens`).
- **Which model is loaded** (`get_model`), **Get the context size** (`get_max_context`), **List models (OpenAI
  format)** (`list_models`).
- **The server's version** (`get_version`): what Check asks. It needs no password, so Check says the server is
  reached, not that the password is right.

## Limits

- A server on the same machine or network as OpenDuct is a private address: the installation's rule on private
  networks decides whether a workflow may reach it.
- An answer comes whole, not as a stream, and a step waits up to five minutes for it.
- A server with a password answers `koboldcpp/protected-model` to **Which model is loaded** when the password is
  missing or wrong, rather than refusing.
- Images, speech, transcription, embeddings, web search, music, saved data, the admin addresses and the other
  services' formats the server also speaks are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action, a request to a server with no password (which must carry no
`Authorization` header) and two refusals (401 and 503, both the description's own examples), at an example
address, with answers shaped as the description's examples and schemas.

```sh
openduct app check apps/koboldcpp --bar 80
openduct app test apps/koboldcpp
```
