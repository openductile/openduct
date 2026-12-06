# TickTick

Tasks and lists of [TickTick](https://ticktick.com): tasks read, added, changed, completed, moved, assigned and
searched, with their comments; lists made, changed and removed; and a workflow started for each new task of a list.

Written by hand from TickTick's own Open API reference, <https://developer.ticktick.com/docs> (its page
`https://developer.ticktick.com/docs/openapi.md`, fetched 2026-11-28). TickTick publishes it under no open licence:
only the API's facts are used here, in our own words.

## Signing in

- **An API token** (a TickTick credential): in TickTick on the web, your avatar → **Settings → Account → API
  Token**; create one and copy it. Sent as `Authorization: Bearer ...`. It reaches the whole account: keep it to
  yourself, and revoke it there if it gets out.
- **Sign in with TickTick** (OAuth 2.0): the install registers an app once at the
  [TickTick Developer Center](https://developer.ticktick.com/manage), with the redirect
  address shown under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`), and enters the client ID
  and client secret there. Each workspace then connects its own account; the permissions asked for are
  `tasks:read` and `tasks:write`.

TickTick calls a list a project. A list's id is in **List my lists**; `inbox` names the inbox.

## Actions

- **Lists**: List my lists (`list_projects`), Look up a list (`get_project`), with its tasks and columns
  (`get_project_data`), List a list's open tasks (`list_project_tasks`), its members (`list_project_members`), Add
  (`create_project`), Change (`update_project`), Delete (`delete_project`).
- **Tasks**: Look up (`get_task`), Add (`create_task`, the default), Change (`update_task`), Complete
  (`complete_task`), Complete many (`complete_tasks`, up to 50), Delete (`delete_task`), Move to another list
  (`move_task`), Assign and Unassign (`assign_task`, `unassign_task`).
- **Finding tasks**: Search (`search_tasks`), by a filter (`filter_tasks`), completed ones
  (`list_completed_tasks`), those not done between two dates (`list_undone_tasks`, at most 14 days). Each gives at
  most 200.
- **Comments**: `list_task_comments`, `add_task_comment`.

Times are written as TickTick writes them: `2026-12-01T09:00:00+0000`. A priority is 0 (none), 1 (low), 3 (medium)
or 5 (high).

## Triggers

- **A new task in a list** (`new_task`), asked every 5 minutes: each task added to a list (of those not done).

## Not done

- Webhooks: TickTick's reference has none. A task completed or changed is not a trigger.
- Project groups, columns, tags, focus records, countdowns and habits; the batch call; revoking a token.
- What a refusal says: the reference gives statuses (401, 403, 404) with "No Content", so no words of TickTick's are
  recorded.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from TickTick's reference (`tests/`): what each request sends, answers of the documented
shapes, both sign-ins, refusals by their status, and the poll (the first one, and one with a new task).

```sh
openduct app check apps/ticktick --bar 80
openduct app test apps/ticktick
```
