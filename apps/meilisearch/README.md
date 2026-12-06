# Meilisearch

Your own [Meilisearch](https://www.meilisearch.com): documents added or changed and taken out of an index (a shop's
products, a help centre's articles), one read, an index searched, and what became of a change. The app talks to your
Meilisearch at the address you give.

## Source

Written by hand from Meilisearch's API description,
<https://www.meilisearch.com/docs/assets/engine-release-assets/meilisearch-openapi-mintlify.json> (version 1.59.0),
with the reference pages at <https://www.meilisearch.com/docs/reference/api>, read on 2026-12-04: the key as a bearer
token; `PUT /indexes/{index_uid}/documents` (add or update) and `POST .../documents/delete-batch`, each answered with
its task; `GET .../documents/{document_id}`; `POST /indexes/{index_uid}/search`; `GET /tasks/{task_id}`; `GET
/indexes`; refusals as `{message, code, type, link}`. Labels and descriptions are our own words.

## Signing in

**Your Meilisearch's address and a key**: the address it is reached at (such as `https://search.shop.example`), and a
key from `GET /keys` with the master key - the **Default Admin API Key** to add and take out documents, the **Default
Search API Key** to search only. It is sent as a bearer token.

## Actions

- **Add or update documents** (`add_documents`): a list of records, each with its id, put into an index - added when
  new, changed field by field when the id is there - the index made when it does not exist (`primary_key` names the
  id's field for a new index). Meilisearch does it in the background: the answer is its task (`taskUid`).
- **Take documents out** (`delete_documents`): by their ids; answered with its task.
- **Get a document** (`get_document`): by its id, with all its fields or those named.
- **Search an index** (`search`): words, a filter on filterable fields (`in_stock = true AND price < 50`), a sort on
  sortable fields (`price:asc`), how many; the `hits` best first and `estimatedTotalHits`.
- **Check a change** (`get_task`): `status` (`enqueued`, `processing`, `succeeded`, `failed`), `details` (documents
  received and indexed) and `error`.
- **List indexes** (`list_indexes`).

## Not done

- Meilisearch's webhooks: they tell of tasks done, not of documents; no trigger is given.
- Index settings (filterable, sortable and searchable fields, synonyms), keys, snapshots and dumps, and deleting by
  filter.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - two products added, two taken out,
one read, a filtered and sorted search, a change that failed, the indexes over two pages, and a search key that cannot
add documents.

```sh
openduct app check apps/meilisearch --bar 80
openduct app test apps/meilisearch
```
