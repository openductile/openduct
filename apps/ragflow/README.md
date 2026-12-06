# RAGFlow

Your own [RAGFlow](https://github.com/infiniflow/ragflow): its datasets and their documents, parsing documents into
passages, passages added by hand, and the passages that best answer a question - each with its similarity.

RAGFlow's chat assistants also speak the OpenAI chat completions API (`/api/v1/openai/<chat id>`): the engine's
**Ask AI** step already reaches an assistant with an AI credential that names that address and the API key - no app
is needed for that. This app is for what RAGFlow does beyond chat: its datasets and its own retrieval.

## Source

Written by hand from RAGFlow's HTTP API reference for release 1.0.0 (`docs/references/http_api_reference.md` in
infiniflow/ragflow at v1.0.0, published at <https://ragflow.io/docs/http_api_reference>; read 2026-12-04) and
"Acquire RAGFlow API Key". Labels are our own words.

## Signing in

- **Address**: your RAGFlow's, such as `http://ragflow.office.example` (OpenDuct needs `--allow-private-network` to
  reach one on your own network).
- **API key**: in RAGFlow, click your avatar (top right), then **API**, and create a key. It is sent as a bearer token.

## Actions

- **Find the passages that answer a question** (`retrieve`, the default): from one or more datasets (and, if you say,
  some documents), best first - each passage's `content`, `document_id`, `document_keyword` (its file name),
  `similarity` (0 to 1, words and meaning together), `term_similarity` and `vector_similarity`. `similarity_threshold`
  (0.2 by default) and `page_size` (30, up to 100) bound them.
- **List datasets** (`list_datasets`): with their document and passage counts; with `include_parsing_status`, how
  many documents are done, running, waiting or failed. Every page.
- **List a dataset's documents** (`list_documents`): newest first, with each one's `run` (UNSTART, RUNNING, DONE,
  FAIL, CANCEL) and `progress`; or one by `id` or `name`. Every page.
- **Parse documents into passages** (`parse_documents`): starts parsing; it runs in the background - list the
  documents to see when each one's `run` is `DONE`.
- **Add an empty document** (`create_empty_document`) and **Add a passage** (`add_chunk`): text of your own, indexed
  at once, without a file.
- **Remove documents** (`delete_documents`).

Uploading a file is a `multipart/form-data` request, which an app file cannot send: use an **HTTP** step with
`multipart: { file: { file: '{{ steps.file }}', name: ... } }` to `POST <address>/api/v1/datasets/<id>/documents`,
with the API key as a bearer credential. Its answer's `data[0].id` is the new document's.

RAGFlow answers most refusals with status 200 and a `code` other than 0: the step fails with its `message`.

## Not done

- Chat assistants, sessions, agents and memory: chat is reached through the OpenAI-compatible address above.
- Creating, changing and removing datasets, and parser settings: set up once in RAGFlow's own pages.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - passages found for a question,
datasets and documents listed, parsing started, an empty document and a passage added, a document removed, a dataset of
another owner refused (with status 200) and an unknown key refused.

```sh
openduct app check apps/ragflow --bar 80
openduct app test apps/ragflow
```
