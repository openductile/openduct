# Plane

Projects, work items, labels and comments in [Plane](https://plane.so) - Plane Cloud or your own server.

## Source

Written by hand from Plane's API reference, <https://developers.plane.so/api-reference> (read 2026-12-04): List
projects, List labels, List work items, Create a work item and Add a comment, all under
`/api/v1/workspaces/{workspace_slug}/`. The labels and descriptions are our own words.

## Signing in

**An API key** (`plane`): in Plane, **Profile settings** → **Personal Access Tokens** → **Add personal access
token**. It is sent as `X-API-Key`. For your own server, give its address too (`https://plane.example.com`); left
empty, Plane Cloud (`https://api.plane.so`) is used. Plane allows 60 requests a minute for a key.

## Actions

Everything is in a workspace, named by its slug (in its address: `app.plane.so/<slug>/`), and most of it in a
project, named by its id (List projects gives it).

- **List projects** (`list_projects`): each with its id and short identifier (`WEB`, for `WEB-42`); every page.
- **List labels** (`list_labels`): a project's labels with their ids, names and colours; every page.
- **List work items** (`list_work_items`): a project's work items - or the one another system knows by its id
  (`external_id` and `external_source`), to find what was made before; every page (up to 2,000).
- **Create a work item** (`create_work_item`, the default): name, description as HTML, priority (`urgent`, `high`,
  `medium`, `low`, `none`), labels, state and assignees by their ids, start and due dates, and another system's id
  for it.
- **Add a comment** (`add_comment`): HTML, for the team (`INTERNAL`) or `EXTERNAL`.

## Triggers

None.

## Not done

- Changing and deleting work items, cycles, modules, states, pages, attachments, links and work logs.
- Plane's webhooks.
- Signing in with OAuth (a Plane app's bearer token).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the reference above, with
made-up data.

```sh
openduct app check apps/plane --bar 80
openduct app test apps/plane
```
