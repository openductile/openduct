# PDFMonkey

[PDFMonkey](https://pdfmonkey.io) makes PDFs (and images) from a template designed in its dashboard and the data a
workflow gives - quotes, invoices, certificates, tickets. Each document comes with a link to download it.

## Source

Written by hand from PDFMonkey's documentation, <https://docs.pdfmonkey.io>, read on 2026-12-04: Authentication,
the Documents API (create, the sync endpoint, document cards, listing, validation errors), Document Statuses, the
Templates API (template cards) and Webhooks. Labels and descriptions are our own words.

## Signing in

**The secret API key** (`pdfmonkey`): PDFMonkey's dashboard, *API Key*.

## Actions

- **Make a document and wait for it** (`generate_document`): from a template's id and its data, with a file name and
  data of one's own (`meta`); waits up to 5 minutes (PDFMonkey's sync endpoint) and gives the document's `status`,
  `filename` and `download_url`. The download link is good for an hour: a workflow's `http` step downloads it as a
  file.
- **Make a document** (`create_document`): started at once (or kept as a draft), ready seconds later.
- **Get a document** (`get_document`): its status and, once made, a fresh download link.
- **List documents** (`list_documents`): of some templates, of one status, changed since a time, or by file name.
- **List templates** (`list_templates`, of a workspace) and **Get the account's details** (`get_account`: its plan
  and the documents left).

## Triggers

- **A document finished** (`document_finished`): documents that reached `success` (or `failure`, when asked) in the
  day before each poll, every 5 minutes, each once. PDFMonkey's webhooks are signed the Svix way - a Base64 key over
  the message's id, time and body - which a trigger here cannot check, so it asks instead.

## Not done

Updating and deleting documents, making and changing templates, and webhooks (above).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, the trigger and two
refusals.

```sh
openduct app check apps/pdfmonkey --bar 80
openduct app test apps/pdfmonkey
```
