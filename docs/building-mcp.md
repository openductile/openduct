# An MCP server for building workflows

`openduct mcp` is an MCP server on standard input and output, for an AI coding assistant that writes workflow files
([workflows as files](coding-assistants.md)). The assistant starts it as a command. It is not a workspace's MCP
server ([MCP](studio/mcp.md), whose tools are the workspace's live workflows): it runs on the machine the files are
on, and its tools are about writing them.

| Tool | What it does |
|---|---|
| `list_apps` | The apps a step or trigger may use: id, name, category and what each does; `query` narrows the list. |
| `show_app` | One app: its actions with their inputs and what they give, its credentials, its triggers, a step to start from (`openduct app show`). |
| `reference` | What a workflow file may say, or one `topic`: `steps`, `triggers`, `apps`, a kind, an app (`openduct reference`). |
| `get_schema` | The JSON Schema of a workflow file without the apps' parts; with `app`, an app's step and trigger; with `write_to`, the whole schema written to a new `.json` file (or one this program wrote). |
| `check_workflow` | `openduct workflow check` on a file. |
| `test_workflow` | `openduct workflow test` on a file: its `sample`, the `input` given, or with `cases` its kept cases. |
| `push_draft` | A file, or a folder of them (`workflows` unless `path` says), saved in the studio as drafts, as `openduct workflow push --draft` does; `dry_run` says what would change. |

What it never does: turn a workflow on or off, or delete one. `push_draft` saves new workflows switched off and new
versions of switched-off ones; a live workflow is refused, and so is a file that says `on: true`. It reads only
files under its folder (`--root`, the folder it is started in unless it says): a path outside is refused. Checks
and test runs run `openduct workflow check` and `openduct workflow test` in a process of their own; a test run
sends nothing.

## Starting it

The reading, checking and testing tools need nothing. `push_draft` needs the studio's address (`--studio` or
`OPENDUCT_STUDIO`) and an API token with the editor role (`OPENDUCT_TOKEN`, or a file given with `--token-file`):
without them it is refused, and the studio holds the token to its role and workflow scopes as for
[CI/CD](cicd.md). Most assistants take an MCP server as a command and its arguments in a JSON file of their
settings, as:

```json
{
  "mcpServers": {
    "openduct": {
      "command": "openduct",
      "args": ["mcp", "--root", "/home/me/orders"],
      "env": { "OPENDUCT_STUDIO": "https://flows.example.com", "OPENDUCT_TOKEN": "odapi_..." }
    }
  }
}
```

It speaks MCP `2026-07-28`, where each request carries its version and there is no handshake, and the earlier
`2025-11-25`, `2025-06-18` and `2025-03-26` after `initialize`. One JSON-RPC message a line each way; standard output
carries nothing else.
