# The `elasticsearch` connector

## To elasticsearch

Stores each message as a document, through the bulk API. A message with a key becomes the document with that id,
so a message stored again replaces it. Without a key, Elasticsearch gives each document an id of its own.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | Where Elasticsearch (or OpenSearch) answers. |
| `index` | required | The index the documents go to. |
| `api_key` | none | An API key. |
| `username`, `password` | none | Basic authentication, instead of an API key. |
| `action` | `index` | `index` (create or replace) or `create` (refuse a document whose id exists). |

A value that is not a JSON object, or a document Elasticsearch refuses (a field that does not match the index's
mapping, for example), goes to `on_error.topic` with Elasticsearch's reason.
