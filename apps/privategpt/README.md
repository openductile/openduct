# PrivateGPT

Your own [PrivateGPT](https://github.com/zylon-ai/private-gpt): documents added to a collection (as text, from an
address, or as a file), passages found by meaning, and questions answered by its own model from those documents.
Nothing leaves your server.

PrivateGPT's chat itself speaks the Claude Messages API: the engine's **Ask AI** and **AI agent** steps already reach
it, with an AI credential that names its address (`http://<server>:8080/v1`) - no app is needed for plain chat. This
app is for what PrivateGPT does beyond chat: its documents and its own search.

## Source

Written by hand from PrivateGPT's documentation (<https://docs.privategpt.dev>, read 2026-12-04): the API Reference
(authentication), the Ingestion guide, and the reference pages for Ingest Content, List Ingested Documents, Delete
Ingested Document, Retrieve Chunks (`/v1/primitives/search`) and Messages (its `semantic_search_v1` tool). How the
Authorization header is checked is from its source (`private_gpt/server/utils/auth.py`). Labels are our own words.

## Signing in

- **Address**: your PrivateGPT's, such as `http://privategpt.office.example:8080`. OpenDuct must be started with
  `--allow-private-network` to reach a server on your own network.
- **Authorization** (only when its sign-in is on): PrivateGPT's sign-in is off by default. When `server.auth.enabled`
  is true in its `settings.yaml`, every request must carry an `Authorization` header equal to `server.auth.secret`
  (such as `Basic c2VjcmV0OmtleQ==`): put that whole value here.

## Actions

- **Add a document** (`ingest`): plain `text`, a `url` PrivateGPT downloads, or a file as Base64 (`file_base64`, from
  an extract step's `base64`), under an id of your own (`artifact`) in a `collection` (`pgpt_collection` when empty).
  `file_name` (with its extension) is kept with it and is what search results name; other `metadata` is kept too.
  Adding the same id again does not replace the old one: remove it first.
- **List documents** (`list_documents`): a collection's documents, with their ids and details.
- **Remove a document** (`delete_document`): a document and its pieces taken out of a collection.
- **Find passages by meaning** (`search`, the default): the passages closest to a question, best first - each one's
  `text`, `score` (higher is closer), `artifact`, `file_name` and `metadata`; with `expand`, the passages before and
  after it. Narrow it to some documents with `artifacts`, and to good matches with `score_threshold`.
- **Ask about the documents** (`ask`): a question answered by PrivateGPT's model, which searches the collection as it
  answers. Gives `answer` (its text) and `content` (every block as PrivateGPT gave it).

## Not done

- Asynchronous ingestion and its status, skills, files of a session, the other tools (web search, database query):
  not needed by the workflows yet.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - text and an address added, a
collection listed, a document removed, passages found, a question asked, and a request with the wrong Authorization
refused.

```sh
openduct app check apps/privategpt --bar 80
openduct app test apps/privategpt
```
