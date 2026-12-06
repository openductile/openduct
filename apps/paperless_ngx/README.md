# Paperless-ngx

Your own [Paperless-ngx](https://docs.paperless-ngx.com), the document archive you run yourself: scanned documents
read (with the text its OCR found), found, titled, tagged and filed, with notes.

## Source

Written by hand from Paperless-ngx's documentation, read on 2026-12-04: the REST API page (`docs/api.md`:
tokens, full-text search, custom field values) and the usage page (`docs/usage.md`: workflows and their webhook
action, placeholders, custom field types) of <https://github.com/paperless-ngx/paperless-ngx>. What those pages do
not list - a document's fields, the list filters, the page size, the notes endpoint - was read in its source
(`src/documents/serialisers.py`, `filters.py`, `views.py`, `src/paperless/views.py`). The API reference of each
installation is at `/api/schema/view/`. Labels and descriptions are our own words.

## Signing in

Paperless-ngx runs on your own server: the credential gives its address (`https://paperless.example.com`), and the
app reaches only that. **An API token**: in Paperless-ngx, the user menu → **My Profile → API Auth Token** (the
circular arrow makes one). It is sent as `Authorization: Token ...`. The documents the app sees and changes are those
the token's user may.

## Actions

- **Get a document** (`get_document`): its title, text, correspondent, document type, storage path and tags (ids),
  dates, custom fields (`[{field, value}]`) and notes.
- **Find documents** (`find_documents`): by a full-text search, all of some tags, a correspondent, or the documents
  like one; every page, up to 500.
- **Change a document** (`update_document`): its title, correspondent, type, storage path, created date, tags (the
  whole list: those it keeps too) or custom fields (a monetary value as `EUR84.20`).
- **Add a note to a document** (`add_note`).
- **List tags, correspondents, types, storage paths or custom fields** (`list_labels`, with `kind`): ids and names,
  every page - to turn a name into the id the other actions take.

## Starting a workflow from Paperless-ngx

Paperless-ngx calls a workflow itself: **Workflows → Add workflow**, a trigger (*Document Added*, *Document Updated*,
with filters such as a tag), and a **Webhook** action - this workflow's address as the URL, a header
`Authorization: Bearer <the workflow's token>`, and parameters for the body such as `doc_id` = `{{ doc_id }}`,
`doc_url` = `{{ doc_url }}`, `title` = `{{ doc_title }}`, `correspondent` = `{{ correspondent }}`. The workflow
then reads the document by its id.

## Not done

- Uploading a document (a multipart form), downloading its file, bulk edits, sharing links, mail rules, users and
  permissions.
- Making tags, correspondents and storage paths: they are made in Paperless-ngx, where their matching rules are set.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a document read, a search over two
pages, a document changed, a note added, the tags listed, and two refusals.

```sh
openduct app check apps/paperless_ngx --bar 80
openduct app test apps/paperless_ngx
```
