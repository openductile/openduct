# Replicate

Any model on [Replicate](https://replicate.com) run by its name and its input - a product video from a photo, a
picture, a voice, text - waited on until it is done or cancelled, and its files downloaded into the run; models found,
and the input each one takes; a run started when a prediction finishes.

## Source

Written by hand from Replicate's HTTP API description, <https://api.replicate.com/openapi.json> (version 1.0.0-a1),
and its pages <https://replicate.com/docs/reference/http>,
<https://replicate.com/docs/topics/predictions/create-a-prediction> and
<https://replicate.com/docs/topics/webhooks/verify-webhook>, read on 2026-12-13: the bearer token;
`POST /v1/predictions` with `version`, `input`, `webhook` and `webhook_events_filter` and the `Prefer: wait=n` and
`Cancel-After` headers; `GET /v1/predictions/{id}` and `POST /v1/predictions/{id}/cancel`; `GET /v1/models`,
`GET /v1/search`, `GET /v1/models/{owner}/{name}` and its versions; `GET /v1/webhooks/default/secret`;
`GET /v1/account`; the `{detail, title, status}` refusals; and the webhook signature. Labels and descriptions are
OpenDuct's own words.

## Signing in

**An API token**: on replicate.com, **Account settings** → **API tokens** → **Create token**. It is sent as a bearer
token, to Replicate's API and to `replicate.delivery`, where Replicate keeps the files its models make and asks for the
token to read them. Models are paid per run from the account's credit: set it up on the account's billing page.

For the trigger, the credential also holds the **webhook signing secret** (`whsec_...`): the action *Get the webhook
signing secret* gives it.

## Actions

- **Run a model** (`create_prediction`): the model - `owner/name` for one of Replicate's official models
  (`google/veo-3.1`, `black-forest-labs/flux-schnell`), `owner/name:version` or a version's id for any other - and its
  input as a record, named as the model's schema names it (*Get a model* shows it). Pictures and other files go in the
  input as https addresses, or as `data:` addresses up to 256 KB. Gives the prediction at once: its `id` and `status`
  (`starting`). Optional:
  - a **webhook** address Replicate calls when the prediction is done (only the `completed` call unless others are
    asked for: `start`, `output`, `logs`) - a waiting step's `{{ links.<step> }}`, or the trigger's address;
  - **wait seconds**, 1 to 60, to hold the request open for a quick model (Replicate's sync mode): its output then
    comes in the answer;
  - **cancel after**, such as `15m`: Replicate cancels it if it is not done by then (5 seconds at least).
- **Get a prediction** (`get_prediction`): its `status` - `starting`, `processing`, `succeeded`, `failed`, `canceled`
  or `aborted` - its `output`, its `error`, `predict_time`, and `files`: the https addresses in its output. Replicate
  removes a prediction's input, output and files an hour after it is made through the API.
- **Wait for a prediction** (`wait_for_prediction`): reads it every 2 seconds - Replicate suggests 1 to 2 - until it is
  `succeeded`, `failed`, `canceled` or `aborted`, for 10 minutes at most; one that fails fails the step with
  Replicate's error.
- **Cancel a prediction** (`cancel_prediction`): one starting or processing is stopped.
- **Download a file** (`download_file`): one of a prediction's `files` as a file of the run, to save, attach or post
  (10 MB at most, the run's limit on a file).
- **List public models** (`list_models`), newest first unless asked otherwise; **Find models** (`search_models`) by
  words, such as `text to video`, with their tags and a description of what each does.
- **Get a model** (`get_model`): its description, its latest version, and the `input` its schema gives - each
  setting's type, default, choices and description - and the `output`. **Get a model's version**
  (`get_model_version`): the same for one version.
- **Get the webhook signing secret** (`get_webhook_secret`) and **Get the account** (`get_account`, what *Check*
  asks).

### Waiting for a long model

A video takes a minute or several. *Wait for a prediction* keeps the step, and the run's worker, busy for up to 10
minutes. A run that is to wait longer, or not hold a worker while it waits, gives *Run a model* a webhook address
and waits for the call instead:

```yaml
- name: video
  replicate:
    action: create_prediction
    credential: replicate
    model: google/veo-3.1
    input: { prompt: "A slow turn of {{ value.product }} on a stand", image: "{{ value.photo_url }}", aspect_ratio: "9:16" }
    webhook: "{{ links.made }}"
    cancel_after: 30m
- name: made
  wait: { webhook: true, timeout: 30m, on_timeout: continue }
- name: done
  replicate: { action: get_prediction, credential: replicate, id: "{{ steps.video.id }}" }
- name: file
  replicate: { action: download_file, credential: replicate, url: "{{ First(steps.done.files) }}" }
```

The waiting step's address is used once and holds no credential, so what it is sent is not taken as it is: the
prediction is read back from Replicate. The run is kept on the log while it waits.

## Trigger

- **A prediction finished** (`prediction_finished`): each prediction that reaches its end - `succeeded`, `failed`,
  `canceled` or `aborted` - when *Run a model* gave the trigger's address as its webhook. Replicate signs each call as
  Standard Webhooks are (`webhook-id`, `webhook-timestamp`, `webhook-signature`); one whose signature does not hold
  with the credential's signing secret is refused, and a call from a prediction still running (an `output` or `logs`
  event) starts nothing. A run gets the prediction, with `files`. Only some statuses can be asked for
  (`succeeded`).

## Not done

- Trainings, deployments, files uploaded to Replicate, collections, hardware and streaming output: Replicate's other
  endpoints.
- A model's choice of input is the person's: Replicate checks it, and *Run a model* passes it on as it is.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-13): `tests/`, with made-up data built from the examples in
Replicate's reference - a video model started with a webhook and a time limit, a quick image model held open for its
answer, a prediction read, followed to its end and followed to a failure, one cancelled, a file downloaded with the
token, models listed over two pages, found by words, a model's and a version's input, the signing secret, the account,
a refusal of an input the model does not take, and four trigger deliveries signed with a made-up secret - one that
succeeded, one forged, one still running, and a failure when only successes are asked for.

```sh
openduct app check apps/replicate --bar 80
openduct app test apps/replicate
```
