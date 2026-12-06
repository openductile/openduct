# Kanboard

Your own [Kanboard](https://kanboard.org), the self-hosted Kanban board: projects, columns and swimlanes, and cards
(tasks) found, created, changed, moved to another column, closed and commented on.

## Source

Written by hand from Kanboard's API documentation (<https://docs.kanboard.org/v1/api/>, read 2026-12-04): the
authentication page and the project, column, swimlane, task, comment and search pages. Labels and descriptions are
our own words.

## Signing in

Every call is a JSON-RPC request to `<your Kanboard>/jsonrpc.php`. Two ways:

- **The application's API token**: Kanboard's **Settings → API** shows it. OpenDuct signs in as the user `jsonrpc`
  with it, which may see and change every project.
- **A user name and personal access token**: from **My profile → API** (users with two-factor sign-in must use a
  token); the calls are limited to what that user may do.

Enter Kanboard's address with the folder it is in, if any (`https://example.com/kanboard`).

## Actions

- **List projects** (`list_projects`), **Find a project by name** (`find_project`).
- **List a project's columns** (`list_columns`) and **swimlanes** (`list_swimlanes`), with their ids.
- **List a project's cards** (`list_tasks`, open ones or closed ones), **Search cards** (`search_tasks`, with
  Kanboard's search: `status:open`, `column:"Done"`, `ref:GH-57`, `tag:bug`, `due:tomorrow`, `#12`), **Get a card**
  (`get_task`, by id or by its external reference). Each card has `id`, `title`, `description`, `column_id`,
  `swimlane_id`, `position`, `is_active`, `reference`, `color_id` and `url`.
- **Create a card** (`create_task`): with a description (Markdown), column, swimlane, external `reference`, `tags`,
  colour, due day and assignee. Gives its `id`.
- **Change a card** (`update_task`), **Move a card to another column** (`move_task`, to the top unless a position is
  given), **Close a card** (`close_task`), **Comment on a card** (`add_comment`, as a user id).

Kanboard answers a call it could not make with `false` and no reason; that comes back as a refusal.

## Triggers

None: Kanboard's webhook is one address for the whole Kanboard, set by an administrator, with a token in the address
instead of a signature; not done here.

## Not done

- Subtasks, files, links between cards, users and groups, automatic actions, and the board's webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - projects, a project by name as a
user, columns, swimlanes, open cards, a search by reference, a card by id and a reference with no card, a card created,
changed, moved to Done, closed and commented on, a move Kanboard could not make, and a wrong token.

```sh
openduct app check apps/kanboard --bar 80
openduct app test apps/kanboard
```
