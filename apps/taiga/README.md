# Taiga

Projects of [Taiga](https://taiga.io) - on Taiga's cloud or a Taiga of your own: their user stories, tasks, issues and
sprints read, added, changed and removed, and a workflow started for each thing added, changed or removed in a
project.

Written by hand from Taiga's own API reference, <https://docs.taiga.io/api.html>, and its webhook reference,
<https://docs.taiga.io/webhooks.html> (their source: `github.com/taigaio/taiga-doc` at `7455fd37cb16`, MPL-2.0; read
2026-11-28). Only the API's facts are used, in our own words.

## Signing in

- **A user name and password** (a Taiga credential): the user name or email and the password of a Taiga account. For
  a Taiga of your own, give its address too (`https://taiga.example.com`); empty, Taiga's cloud (`api.taiga.io`) is
  used.

Taiga's API takes a token that the user name and password are traded for (`POST /api/v1/auth`), and the token runs
out. So each action asks for a token first and then makes its own request with it (`Authorization: Bearer ...`): two
requests an action. An account that signs in through GitHub or another service has no password of its own for this;
give it one in Taiga, or use an account made for the workflows.

## Actions

- **Projects**: List projects (`list_projects`), Look up a project (`get_project`), by its slug
  (`get_project_by_slug`), List a project's members (`list_members`), List sprints (`list_milestones`).
- **User stories**: List (`list_user_stories`), Look up (`get_user_story`), Add (`create_user_story`, the default),
  Change (`update_user_story`), Delete (`delete_user_story`).
- **Tasks**: `list_tasks`, `get_task`, `create_task`, `update_task`, `delete_task`.
- **Issues**: `list_issues`, `get_issue`, `create_issue`, `update_issue`, `delete_issue`.
- **Ids to choose from**: the statuses of user stories, tasks and issues (`list_user_story_statuses`,
  `list_task_statuses`, `list_issue_statuses`), and Who am I (`get_me`).

A list is asked for whole (`x-disable-pagination: True`), as Taiga's reference allows. To change something, Taiga
asks for the version it has now (its `version`, from looking it up): a change made on an older version of the same
fields is refused.

## Triggers

- **Something added, changed or removed in a project** (`project_change`): Taiga's webhook. Turning the workflow on
  makes the project a webhook with a key of its own (`POST /api/v1/webhooks`), and turning it off removes it; each
  delivery's `X-TAIGA-WEBHOOK-SIGNATURE` (HMAC-SHA1 of the body with the key, in hex) is checked. Only some kinds
  (`userstory`, `task`, `issue`, `milestone`, `wikipage`) and happenings (`create`, `change`, `delete`) if said.
  Taiga's test delivery runs nothing. A Taiga of your own needs `WEBHOOKS_ENABLED = True` in its settings.

## Not done

- Signing in once and keeping the token (and its refresh token): the engine has no sign-in that trades a name and
  password for a token, so each action signs in again. Application tokens (`Authorization: Application ...`) are not
  done either: their token comes encrypted (JWE) from a flow of several steps.
- Epics, wiki pages, attachments (uploads are multipart), comments, votes, watchers, custom attributes, searches and
  the importers.
- What a refusal says: Taiga's reference shows no refusal's body, only the status 429 for too many requests, so no
  words of Taiga's are recorded.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Taiga's reference (`tests/`): the sign-in and what each request then sends with its token,
answers with the fields the reference shows, a Taiga of one's own, a refusal by its status, and webhook deliveries
signed with the key, with another key, of a kind not asked for, and Taiga's test delivery; registering and removing the
webhook.

```sh
openduct app check apps/taiga --bar 80
openduct app test apps/taiga
```
