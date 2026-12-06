# OpenHands

Give [OpenHands](https://openhands.dev) Cloud a coding task on a repository - fix an issue, update a dependency,
write tests - and follow it until it is done.

## Source

Written by hand from OpenHands' [Cloud API guide](https://docs.openhands.dev/openhands/usage/cloud/cloud-api) (the V1
app conversations), read 2026-12-04. The V0 API (`/api/conversations`) is deprecated and not used. Labels and
descriptions are our own words.

## Signing in

An API key from OpenHands Cloud (**Settings → API Keys**; it is shown once), sent as `Authorization: Bearer <key>`.
The repositories a task may work on are the ones the OpenHands account has connected (its GitHub, GitLab or
Bitbucket sign-in).

## Actions

- **Start a task** (`start_task`): a first message - the task - and the repository (`owner/repo`). It gives a start
  task, whose `status` goes from `WORKING` through `WAITING_FOR_SANDBOX`, `PREPARING_REPOSITORY` and
  `SETTING_UP_SKILLS` to `READY` (or `ERROR`); `app_conversation_id` is there once it is `READY`.
- **Look up a start task** (`get_start_task`): by its id.
- **Look up a conversation** (`get_conversation`): its `sandbox_status` (`STARTING`, `RUNNING`, `PAUSED`, `ERROR`,
  `MISSING`) and, while the sandbox runs, `execution_status` (`idle`, `running`, `paused`,
  `waiting_for_confirmation`, `finished`, `error`, `stuck`), with its title and repository.

## Triggers

None: OpenHands' API sends no webhooks. Look a task up again after a while (a workflow that waits).

## Not done

- Messages sent to a conversation after the first, pausing and resuming, files from the sandbox, and the
  conversation's events.
- A self-hosted OpenHands: the address is OpenHands Cloud's.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): made-up values in the shape OpenHands' guide gives.

```sh
openduct app check apps/openhands --bar 80
openduct app test apps/openhands
```
