# AFFiNE

Documents in an [AFFiNE](https://affine.pro) Cloud workspace, through the workspace's own MCP server: searched by
words and meaning, and read whole as Markdown.

## Source

Written by hand from AFFiNE's MCP integration page, <https://affine.pro/mcp>, read on 2026-12-04 (the server's
address, its credential and its tools), and from AFFiNE's own server code
(`packages/backend/server/src/plugins/copilot/mcp/provider.ts` in github.com/toeverything/AFFiNE) for each tool's
arguments and answer. Labels and descriptions are our own words.

## Signing in

In AFFiNE: **Settings** → **Integrations** → **MCP Server** → **Create credential**: a label, *Read only* (enough for
both actions) and an expiry. The credential (`aff_mcp_v1...`) is shown once. Give the workspace's id too: it is in
the workspace's address, and in the MCP address shown there (`https://app.affine.pro/api/workspaces/<id>/mcp`).

## Actions

- **Search documents** (`search_documents`, the tool `doc_search`): passages matching the words or meaning given -
  whiteboards' text included, never files or attachments - each with its document's `doc_id`, `title` and
  `excerpt`, under `hits`; at most 20, only within the documents named when given.
- **Read a document** (`read_document`): its whole content as `markdown`, by its id (in the document's address).

## Not done

- A self-hosted AFFiNE: an app's MCP server must be on the app's own hosts, so another server's address cannot be
  given. AFFiNE's MCP server also needs AI features turned on there.
- Writing documents: AFFiNE offers its write tools only on its development and canary servers.
- Listing documents: the MCP server has no such tool; name the documents, or find them by search.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a search, a document read, and a
document that is not there refused in AFFiNE's words.

```sh
openduct app check apps/affine --bar 80
openduct app test apps/affine
```
