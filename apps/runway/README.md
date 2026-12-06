# Runway

Videos and images made with [Runway](https://runwayml.com)'s models from a prompt or a picture - b-roll, product
shots, social clips - started, followed until they are done, and the addresses of their files; the credits left.

## Source

Written by hand from Runway's API reference, <https://docs.dev.runwayml.com/api/>, and its description,
<https://docs.dev.runwayml.com/openapi.json>, read on 2026-12-04: the bearer key and the `X-Runway-Version: 2024-11-06`
header; `POST /v1/text_to_video`, `/v1/image_to_video` and `/v1/text_to_image`, each answered with the task's `id`;
`GET` and `DELETE /v1/tasks/{id}`; `GET /v1/organization`; and the `{error, issues}` refusals. Labels and descriptions
are our own words.

## Signing in

**An API key**: in Runway's developer portal (dev.runwayml.com), **API Keys** → **Create**. It is sent as a bearer
token, with the API version header Runway asks for. Generations use the organisation's credits: buy them in the portal.

## Actions

- **Make a video from a prompt** (`text_to_video`): the model (`gen4.5` by default; `veo3.1`, `kling3.0_standard` and
  others take their own sizes and lengths), what it shows, the size (`1280:720` by default or `720:1280`), the seconds
  (5 by default) and a seed. Gives the task's `id`.
- **Make a video from a picture** (`image_to_video`): the first frame's https address, how it moves, the model, size,
  seconds and seed.
- **Make an image from a prompt** (`text_to_image`): the model (`gen4_image` by default), the prompt and the size.
- **Get a task** (`get_task`): `status` - `PENDING`, `THROTTLED`, `RUNNING` (with `progress`), `SUCCEEDED` (with
  `output`, the files' addresses, good for a day or two: save the file soon), `FAILED` (with `failure` and
  `failureCode`) or `CANCELLED`. Runway asks that a task be read no more than every five seconds; a video takes a
  minute or more, so wait between reads (a workflow's `wait` step).
- **Cancel or delete a task** (`cancel_task`): one still waiting or running is cancelled, one done deleted.
- **Credits left** (`get_organization`): `creditBalance`, the tier's limits and each model's use.

## Not done

- Uploads, avatars, voices, audio, 3D and the recipes: Runway's other endpoints, which the templates here do not need
  yet.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a clip from a prompt, one from a
product photo with another model, an image from a prompt, a finished task and one still running, a task cancelled, the
credits left, and a refusal for a size the model does not make.

```sh
openduct app check apps/runway --bar 80
openduct app test apps/runway
```
