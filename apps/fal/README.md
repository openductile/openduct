# fal

Any model on [fal](https://fal.ai) run through its queue by its endpoint id and its input - a product video from a
photo, a picture, a voice - with its status, its result once it is done or waited on, cancelled, and its files
downloaded into the run; models found, with the API description of each.

## Source

Written by hand from fal's Queue API reference (<https://fal.ai/docs/api-reference/inference-api/queue/submit>, and
its *status*, *result* and *cancel* pages), its queue guide
(<https://fal.ai/docs/documentation/model-apis/inference/queue>), its key-based authentication page and its Platform
API's model list (<https://fal.ai/docs/api-reference/platform-apis/v1/models>), read on 2026-12-13: the
`Authorization: Key ...` header; `POST https://queue.fal.run/{endpoint id}` with the model's input as the body, the
`fal_webhook` query parameter and the `X-Fal-Request-Start-Timeout` and `X-Fal-No-Retry` headers;
`GET .../requests/{id}/status`, `GET .../requests/{id}` and `PUT .../requests/{id}/cancel`; `GET
https://api.fal.ai/v1/models`; and the `{detail}`, `{error}` and `{status}` refusals. Labels and descriptions are
OpenDuct's own words.

## Signing in

**An API key**: in fal's dashboard (fal.ai), **API Keys** → **Add key**. It is sent as `Authorization: Key <key>`.
Models are paid per request from the account's credits: add them on the dashboard's billing page.

## Actions

- **Run a model** (`submit`): the model's endpoint id as its API page gives it (`fal-ai/veo3.1`,
  `fal-ai/veo3.1/image-to-video`) and its input as a record, named as the model's schema names it (*Get a model's API
  schema* shows it). Pictures go in the input as https addresses (`image_url`). Gives the request at once: its
  `request_id`, `status` (`IN_QUEUE`), its place in the queue and the addresses to follow it. Optional: a **webhook**
  address fal calls with the result when it is done; **start within**, the seconds it may wait in the queue before
  fal gives up on it; **no retry**, so a passing runner error is not tried again.
- **Get a request's status** (`get_status`): `IN_QUEUE` with `queue_position`, `IN_PROGRESS`, or `COMPLETED` with
  `inference_time` - and `error` and `error_type` when it failed. With **logs**, the runner's log lines (only for a
  model of the account's own).
- **Get a request's result** (`get_result`): the model's `output` as it gives it, and `files`: the addresses of the
  files in it (`video`, `images`, `audio` and the like). One not yet done is refused: *Request is still in progress*.
  fal keeps a result for an hour - 6 minutes when it is 10 KB or more.
- **Wait for a result** (`wait_for_result`): reads the status every 5 seconds until it is `COMPLETED`, for 10 minutes
  at most, then gives the result; one that failed fails the step with fal's error. fal names no interval for reading
  the status: every 5 seconds is OpenDuct's.
- **Cancel a request** (`cancel`): one in the queue is taken out (`OK`); one in progress is asked to stop
  (`CANCELLATION_REQUESTED` - it may still finish); one already finished is refused.
- **Download a file** (`download_file`): one of a result's `files` as a file of the run, to save, attach or post
  (10 MB at most, the run's limit on a file). fal keeps them as the account's media settings say.
- **Find models** (`search_models`): by words, category (`text-to-video`, `image-to-video`, `text-to-image` ...) or
  status, in fal's own order (what is trending, or what fits the words best) or the newest first. **Get a model's API schema** (`get_model`): a model's name, category and
  description, and the OpenAPI description of its endpoint - the input it takes and the output it gives.

The status, result and cancel actions take the endpoint id as it was submitted and the request's id; fal's address
for them leaves out the endpoint's path (`fal-ai/veo3.1/image-to-video` is followed at `fal-ai/veo3.1`), as fal's
reference says.

### Waiting for a long model

A video takes a minute or several. *Wait for a result* keeps the step, and the run's worker, busy for up to 10
minutes. A run that is to wait longer, or not hold a worker while it waits, gives *Run a model* a webhook address and
waits for the call instead:

```yaml
- name: video
  fal:
    action: submit
    credential: fal
    model: fal-ai/veo3.1/image-to-video
    input: { prompt: "A slow turn of {{ value.product }} on a stand", image_url: "{{ value.photo_url }}", aspect_ratio: "9:16" }
    webhook: "{{ links.made }}"
- name: made
  wait: { webhook: true, timeout: 30m, on_timeout: continue }
- name: done
  fal: { action: get_result, credential: fal, model: fal-ai/veo3.1/image-to-video, request_id: "{{ steps.video.request_id }}" }
- name: file
  fal: { action: download_file, credential: fal, url: "{{ First(steps.done.files) }}" }
```

The waiting step's address is used once and holds no credential, so what it is sent is not taken as it is: the
result is read back from fal. The run is kept on the log while it waits.

## Not done

- A trigger for fal's webhook calls: fal signs them with ED25519 keys it publishes and rotates (a key set read from
  fal), which the signatures an app's trigger can check do not cover. A waiting step's one-time address takes them,
  as above.
- The status stream, files uploaded to fal's storage, and fal's own deployed apps: fal's other endpoints.
- A model's choice of input is the person's: fal checks it, and *Run a model* passes it on as it is.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-13): `tests/`, with made-up data built from the examples in fal's
reference - a video model put in the queue with a webhook and a start limit, a status in progress with its logs, a
video's and an image model's results, a result asked for too soon, a request followed to its result and to a failure,
one cancelled and one cancelled too late, a file downloaded, models found over two pages, a model's API description,
and a refusal of an input the model does not take.

```sh
openduct app check apps/fal --bar 80
openduct app test apps/fal
```
