# Vikunja

Your own [Vikunja](https://vikunja.io), the open-source to-do list app: tasks found by a filter (due today, overdue,
by project or label), read, added, changed and commented on, and a run each time a task in a project is added,
changed or done.

## Source

Written by hand from Vikunja's API description (`pkg/swagger/swagger.yaml` in go-vikunja/vikunja at v2.8.0, the
same one each Vikunja serves at `/api/v1/docs`) and its documentation, <https://vikunja.io/docs/filters/> and
<https://vikunja.io/docs/webhooks/>, read on 2026-12-04; how a webhook delivery is signed is from
`pkg/models/webhooks.go`. Labels and descriptions are our own words.

## Signing in

- **Address**: your Vikunja's, such as `https://tasks.example.com` (without `/api/v1`).
- **API token**: in Vikunja, **Settings** → **API Tokens** → **Create a token**, allowed what the workflow uses
  (tasks: read all, create, update; projects: read all; webhooks for the trigger). It is sent as a bearer token.

## Actions

- **Find tasks** (`list_tasks`): every task you can see, narrowed by a Vikunja `filter` - such as
  `done = false && due_date < now+1d/d` (not done, due by the end of today, overdue included), `priority >= 3`,
  `project = 12`, `labels in 1, 5` - read in a `timezone`, or by words; sorted by `due_date`, `priority`, `title`...
  Every page, up to 500. A task with no due date has `0001-01-01T00:00:00Z`.
- **Get a task** (`get_task`).
- **Add a task** (`create_task`): to a project, with a description, due date, priority (1 low to 5 do now), start
  and end.
- **Change a task** (`update_task`): what is given - title, description, done, due date, priority. Vikunja writes
  every field of a task it is sent, so the task is read first and sent back with the changes.
- **Comment on a task** (`add_comment`).
- **List projects** (`list_projects`): for the project ids the other actions ask for.

## Triggers

- **A task added, changed or done** (`task_event`): each event of one project - `task.created`, `task.updated`
  (marking a task done is an update), `task.deleted`, `task.assignee.created`, `task.comment.created` and others -
  as `{event_name, time, data: {task, doer}}`. Turning the workflow on adds a webhook to the project with a secret
  of its own (`PUT /projects/{id}/webhooks`); each delivery's `X-Vikunja-Signature` is checked against it, and one
  that does not match runs nothing. Turning it off removes the webhook.

## Not done

- Labels, assignees, attachments, reminders, buckets and views, teams and link shares.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - tasks due by tonight, one read,
one added, one marked done (read, then sent back), a comment, the projects, a task not found, a signed task event, a
forged one, and the webhook added and removed.

```sh
openduct app check apps/vikunja --bar 80
openduct app test apps/vikunja
```
