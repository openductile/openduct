# Open Notebook

Your own [Open Notebook](https://github.com/lfnovo/open-notebook): notebooks and their sources (web pages and
texts), searching them by words or by meaning, and questions answered from them by Open Notebook's own models.

Open Notebook has no chat address of the OpenAI kind: its answers come from its own pipeline (a model plans the
searches, one answers from each, one writes the final answer), which **Ask your notebooks** runs.

## Source

Written by hand from Open Notebook's documentation at release v1.16.0 (`docs/7-DEVELOPMENT/api-reference.md`, read
2026-12-04: the `/api` prefix, the password as a bearer token, background processing, errors as `{detail}`). That
page names the OpenAPI schema each instance serves at `/docs` as the reference; it is generated from the code, which
was read for each request and answer: `api/models.py`, `api/routers/{notebooks,sources,search,models}.py`, and the
search functions in `open_notebook/database/migrations/26.surrealql`. Labels are our own words.

## Signing in

- **Address**: the API's, port 5055 by default (`http://notebook.office.example:5055`); through the web front end,
  `http://<server>:8502` serves `/api` too. OpenDuct needs `--allow-private-network` for one on your own network.
- **Password**: Open Notebook's `OPEN_NOTEBOOK_PASSWORD`, when it is set; sent as `Authorization: Bearer <password>`.
  With none set, every request passes.

## Actions

- **Ask your notebooks** (`ask`, the default): a question answered from all notebooks, or one (`notebook_id`). It
  takes the ids of three models - Get the default models gives them (`default_chat_model` fits all three). Gives
  `answer`, which names its sources as `[source:...]` ids.
- **Search your sources** (`search`): by meaning (`type: vector` - each result's `similarity` and the passages that
  `matches`) or by words (`text`, with `relevance`); each result's `id`, `parent_id` (its source) and `title`.
- **List notebooks** (`list_notebooks`) and **Make a notebook** (`create_notebook`).
- **Add a source** (`add_source`): a web page (`url`) or a text (`content`) into notebooks, embedded for searching by
  meaning; in the background unless `in_background` is false. **Check a source** (`get_source_status`) says when it
  is `completed` (or `failed`, and why).
- **List sources** (`list_sources`): of all notebooks or one, every page.
- **Get the default models** (`get_default_models`).

## Not done

- Uploading files (a multipart form; an HTTP step can send one to `POST /api/sources`), notes, chat sessions,
  transformations, podcasts and settings.
- Page numbers: a search names the source and what matched, not a page.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a question asked, a search by
meaning, notebooks listed and made, a link and a text added, a source's status, sources listed, the default models, an
ask refused for want of an embedding model and a wrong password refused.

```sh
openduct app check apps/open_notebook --bar 80
openduct app test apps/open_notebook
```
