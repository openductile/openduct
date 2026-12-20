# Open WebUI

Your own [Open WebUI](https://openwebui.com): an answer from any of its models - over your files and knowledge bases
when you name them - with files uploaded and knowledge bases kept up to date.

## Source

Written by hand from Open WebUI's documentation (<https://docs.openwebui.com/reference/api/>, read on 2026-12-19
from its source, `open-webui/docs`): Quickstart (API keys), Completions (`POST /api/chat/completions` with `files`,
the `sources` in its answer; `POST /api/embeddings`), Models (`GET /api/models`) and Files & Knowledge (uploading a
file as a form, listing files, a file's processing status, deleting one; listing and creating knowledge bases; adding
a file to one and removing it). The documentation says paths under `/api/v1` can change between releases. A
refusal's `{detail: ...}` is from its code (`open-webui/open-webui`, `backend/open_webui/routers` and
`constants.py`). Labels and descriptions are our own words.

## Signing in

Give your Open WebUI's address (`http://localhost:3000` on the machine it runs on) and an API key. An administrator
turns **API Keys** on under Settings > Authentication (other users also need the API Keys permission); then, under
Settings > Profile > API keys, **Create new secret key** and copy the `sk-...` key. It is sent as
`Authorization: Bearer ...`, and every call runs as that user, with their models, files and permissions. Where an
administrator has restricted keys to some endpoints, the paths this app calls must be among them.

Open WebUI also speaks the chat completions API (base address `<address>/api/v1`), so an **AI credential** with that
address and the key sends a workflow's AI steps through it. This app adds what those steps do not do: answers over
files and knowledge bases, with their sources, and the files and knowledge bases themselves.

## Actions

- **Ask a model** (`chat`): `files` names files (`type: file`) and knowledge bases (`type: collection`) to search
  first; the passages found are in `sources`.
- **Embed text** (`embed`), **List models** (`list_models`, what Check asks).
- **Upload a file** (`upload_file`): a run's file; it waits for processing (`data.status`), and with a
  `knowledge_id` the server adds it to that knowledge base.
- **List files** (`list_files`), **A file's processing status** (`file_status`), **Delete a file** (`delete_file`).
- **List knowledge bases** (`list_knowledge`), **Create a knowledge base** (`create_knowledge`).
- **Add a file to a knowledge base** (`add_file_to_knowledge`), **Remove a file from a knowledge base**
  (`remove_file_from_knowledge`).

## Not done

- Streaming, saving a reply into a chat, tools run by the server, the Anthropic and Ollama addresses.
- Searching a knowledge base without a model (`/api/v1/retrieval/query/collection`) and listing a knowledge base's
  files: the documentation names them and shows no answer. Directories, folder sync, indexing a web page.
- Audio, images, users and groups, workspace models' own management.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges only (added 2026-12-19): `tests/`, with made-up data. The documentation describes most answers
in words (a file "with its `id`", lists as `{"items": [...], "total": n}`, `data.status`, `sources`) and shows few
whole: the recordings hold those fields and little else. What deleting a file and adding or removing a knowledge
base's file answer is not shown, so those three actions give what was asked and whether it was done. The refusal
(400, a file not yet processed) is in the words of Open WebUI's code.

```sh
openduct app check apps/open_webui --bar 80
openduct app test apps/open_webui
```
