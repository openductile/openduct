# LlamaCloud

Read documents with [LlamaCloud](https://cloud.llamaindex.ai) (LlamaParse and its companions): a document into
Markdown or text, fields out of it, which kind it is, and the indexes of your documents searched.

## Signing in

- **An API key** (`llamacloud`): made in LlamaCloud, <https://cloud.llamaindex.ai>, under **API Keys**. It is sent as
  `Authorization: Bearer <key>`. An account in Europe gives the address `https://api.cloud.eu.llamaindex.ai` in the
  credential. A key that is not one project's names the project in each action (`project_id`). For the trigger, the
  credential also holds a webhook's signing secret.

## How a document is read

1. **Read a document** (`parse_document`) sends it by its web address (or a file of the project) with a tier (`fast`,
   `cost_effective`, `agentic`, `agentic_plus`); the answer is a **job**.
2. A workflow waits (a `wait` step), then **Get a parse job** (`get_parse_job`) until `COMPLETED` - or starts from the
   **A job changed** trigger.
3. **Get a document's text** (`get_parse_result`) gives it page by page, as Markdown, text or items.

The job's id (`pjb-...`) is then what **Take fields out of a document** (`extract_data`) and **Sort a document**
(`classify_document`) read from; each is a job too (`get_extract_job`, `get_classify_job`).

## Actions

- Reading: `parse_document`, `get_parse_job`, `get_parse_result`, `list_parse_jobs`, `cancel_parse_job`,
  `delete_parse_job`.
- Fields: `extract_data`, `get_extract_job`, `list_extract_jobs`, `cancel_extract_job`, **Draft the fields to read**
  (`generate_schema`).
- Sorting: `classify_document`, `get_classify_job`, `list_classify_jobs`.
- Files of the project: `list_files`, `get_file`, **Get an address to download a file** (`get_file_download`),
  `delete_file`.
- Indexes: `list_indexes`, `get_index`, `sync_index`, **Search an index** (`search_index`).
- `list_projects`, `list_webhooks`.

## Triggers

- **A job changed** (`job_event`): each event a webhook of the project sends (`parse.success`, `parse.error`,
  `extract.success`, `classify.success` ...), checked against its `LC-Signature` header (`sha256=` and the
  HMAC-SHA256 of the body, in hex, with the webhook's signing secret). The webhook is made in LlamaCloud with the
  workflow's address and a signing secret of your own; copy the secret into the credential, and name the webhook's
  id (`list_webhooks`) in the jobs that should tell it (`webhook_ids`). A webhook with no signing secret is not
  taken.

## Source

Facts (hosts, paths, fields, sign-in, the webhook's signature) from LlamaCloud's own API description,
<https://api.cloud.llamaindex.ai/api/openapi.json> ("Llama Platform" 0.1.0, OpenAPI 3.1, fetched 2026-11-28; no
licence stated, so the labels and descriptions here are our own words), and its pages on webhooks
(<https://developers.llamaindex.ai/python/cloud/general/webhooks/>) and regions
(<https://developers.llamaindex.ai/python/cloud/general/regions/>), read 2026-11-28. Written by hand after
`openduct app from-openapi` showed the operations.

## Not done

- Sending a file itself (`/api/v2/parse/upload`, `/api/v1/beta/files`: multipart uploads): a document is given by
  its web address, or as a file already in the project.
- Several `expand` values in one request (a list in the query, sent once for each value): **Get a document's text**
  asks for one form at a time.
- Making, changing and removing webhooks, saved configurations, pipelines, data sources, directories, batches,
  chat, split and verify jobs, extract reviews.
- **Sync an index** answers 202 with a body the description leaves open; the step gives `{syncing, index_id}`.
- The description gives no wording for refusals. The recorded 409 (a running job is not deleted) holds the
  documented `reason`, `job_running`, with the description's own sentence as its message; the recorded 422 holds
  the documented shape with a stand-in for `msg`.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description, with made-up values; the webhook delivery is signed as
LlamaCloud documents it, with a tool of our own.

```sh
openduct app check apps/llamacloud --bar 80
openduct app test apps/llamacloud
```
