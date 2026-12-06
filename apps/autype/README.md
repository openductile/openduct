# Autype

Make documents with [Autype](https://autype.com): a PDF, Word or OpenDocument file from Markdown or from a document
of your workspace, one at a time or many at once, filled with your data.

## Signing in

- **An API key** (`autype`): in Autype, **Settings → API keys** (it starts with `ak_`). It is sent as the `X-API-Key`
  header. For the trigger, the credential also holds an Engine webhook endpoint's signing secret.

## How a file is made

Making a file is a job. **Make a file from Markdown** (`render_markdown`), **Make a file from a document**
(`render_document`) and **Make a file from a saved record** (`render_record`) answer with the job's id; a workflow
waits (a `wait` step) and asks **Get a render job** (`get_render_job`) until it is `COMPLETED` - or starts from the
**A job finished** trigger. The job's `downloadUrl` gives the file with no key, for a while (an HTTP step fetches it).
**Make many files from a document** (`bulk_render`) and **Get a bulk job** (`get_bulk_job`) do the same for a ZIP of
files, one for each set of values.

## Actions

- Files: `render_markdown`, `render_document`, `get_render_job`, `list_render_jobs`, `bulk_render`, `get_bulk_job`.
- Documents and projects: `list_projects`, `create_project`, `list_documents`, **Create a document from Markdown**
  (`create_document`), `get_document`, `get_document_markdown`, **Change a document from Markdown**
  (`update_document`), `get_document_variables`.
- Saved records (a document's filled-in copies): `list_records`, `create_record`, `get_record`, `update_record`,
  `archive_record`, `render_record`.
- Templates: `list_templates`, `get_template`.
- `list_files`, `get_tool_job` (the file tools' files and jobs), `get_account`.

## Triggers

- **A job finished** (`job_finished`): each event a reusable Engine webhook endpoint sends when a job completes or
  fails, checked against its `Autype-Signature` header (`t=<time>,v1=<signature>`: the HMAC-SHA256, in hex, of
  `<time>.<body>` with the endpoint's signing secret; older than five minutes is refused). The endpoint is made in
  Autype: **Engine → Integrations**, add a webhook endpoint with the workflow's address, and copy the signing secret
  (shown once) into the credential.

## Source

Facts (host, paths, fields, sign-in) from Autype's own API description,
<https://docs.autype.com/api-reference/openapi.json> ("Autype Developer API" 1.0, OpenAPI 3.0, fetched 2026-11-28;
no licence stated, so the labels and descriptions here are our own words), and its pages on authentication
(<https://docs.autype.com/api-reference/authentication>, the refusals' words) and webhooks
(<https://docs.autype.com/api-reference/webhooks>, the events and their signature), read 2026-11-28. Written by hand
after `openduct app from-openapi` showed the operations.

## Not done

- Sending a file (`/tools/files/upload`, `/images/upload`, `/bulk-render/file`, `/import/docx`: multipart uploads).
  The file tools (merge, split, rotate, watermark, protect, compress, PDF to image, forms, DOCX/ODT/HTML/image to
  PDF, placeholders, Lens OCR, classify and extract) all take the id of an uploaded file, so they wait for uploads;
  their files and jobs can be read (`list_files`, `get_tool_job`).
- Downloading a made file with the key (a file body): the job's `downloadUrl` is fetched as it is.
- Rendering from Autype's document JSON, page images, validation and readiness checks, styles, reusable blocks, the
  per-request `webhook` of a job (not signed).
- The refusal recorded holds the documented message only; Autype's page gives no whole error body.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description, with made-up values; the webhook deliveries are signed as
Autype documents it, with a tool of our own.

```sh
openduct app check apps/autype --bar 80
openduct app test apps/autype
```
