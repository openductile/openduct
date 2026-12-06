# CloudConvert

Files turned from one format into another - documents to PDF, pictures, sound, video, spreadsheets, presentations -
made smaller, and any other job of [CloudConvert](https://cloudconvert.com)'s.

Written by hand from CloudConvert's API reference, <https://cloudconvert.com/api/v2> (API v2, read 2026-11-28): the
introduction (errors, rate limits), Jobs, Convert Files, Optimize Files, Import Files, Export Files, Webhooks and
Users pages. CloudConvert publishes no API description file, and its documentation states no licence, so the labels
and descriptions are our own words.

## Signing in

- **An API key** (`cloudconvert`): in the CloudConvert dashboard, **Authorization**, **API Keys**: create a key with
  the scopes `task.read` and `task.write` (and `user.read` for the account's credits, `webhook.read` and
  `webhook.write` for the triggers). It is sent as `Authorization: Bearer`.

## Actions

- **Convert a file** (`convert_file`, the default): the file at `url` turned into `output_format`, waited for; the
  answer's `url` is the new file's address, good for 24 hours. It is one job of three tasks - the file fetched,
  converted, and given an address - run at CloudConvert's waiting address (`sync.api.cloudconvert.com`), for up to 5
  minutes.
- **Make a file smaller** (`optimize_file`): a PDF, PNG or JPG compressed, the same way.
- **Start a job** (`create_job`) and **Run a job and wait for it** (`run_job`): any tasks CloudConvert has, as a
  record by names of your own - imports (`import/url`, `import/base64`, `import/raw`), `convert` with a format's own
  options, `optimize`, `archive`, exports (`export/url`, `export/s3`). CloudConvert's Job Builder writes such
  records.
- **Look up a job** (`get_job`), **Wait for a job** (`wait_for_job`), **List jobs** (`list_jobs`), **Delete a job**
  (`delete_job`).
- **Look up the account** (`get_user`): the credits left.

A job that fails is answered by CloudConvert with `200` and the status `error`: the waiting actions fail the step
with what the failed task says (its message and code). For long work - a video - start the job and take its end
with a trigger rather than wait.

## Triggers

- **A job finished** (`job_finished`) and **A job failed** (`job_failed`): CloudConvert tells the workflow as it
  happens. Turning the workflow on makes a webhook in the account (`POST /webhooks`) and keeps the signing secret
  CloudConvert gives; turning it off deletes it. Each delivery is checked against its `CloudConvert-Signature` (an
  HMAC-SHA256 of the body, in hex). For a webhook made in the dashboard by hand, put its signing secret in the
  credential.

## Not done

- A file given as its bytes (`import/upload` is a form upload to another address in two steps); a run's file goes
  through an address, or as base64 text in a job of your own (`import/base64`, under 10 MB).
- Tasks on their own (list, show, cancel, retry), the list of formats and engines, the sandbox
  (`sandbox.api.cloudconvert.com`), signed URLs.
- Ready-made actions for a website's picture, merging, thumbnails, watermarks and metadata: they are tasks of a job
  of your own.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API reference with made-up values (`tests/`): each action, a failed job (answered
200), a list over two pages, refusals (422 with what is wrong, 429), deliveries signed as CloudConvert documents
(computed apart from OpenDuct) - finished, failed, another event passed, a forged one refused - and the webhook made and
deleted.

```sh
openduct app check apps/cloudconvert --bar 80
openduct app test apps/cloudconvert
```
