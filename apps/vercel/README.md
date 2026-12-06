# Vercel

[Vercel](https://vercel.com)'s deployments and projects: each deployment with who made it, its commit, its state and
its address, a build cancelled, and a run for each deployment that is ready, failed or was made.

## Source

Written by hand from the Vercel REST API's description, <https://openapi.vercel.sh/>, with
<https://vercel.com/docs/rest-api/errors>, <https://vercel.com/docs/webhooks> and
<https://vercel.com/docs/webhooks/webhooks-api>, read on 2026-12-04: the bearer access token and `teamId`; `GET
/v7/deployments` (pages by `pagination.next` as `until`); `GET /v13/deployments/{idOrUrl}`; `PATCH
/v12/deployments/{id}/cancel`; `GET /v10/projects` (pages by `pagination.next` as `from`); `GET /v2/user`; `POST
/v1/webhooks` and `DELETE /v1/webhooks/{id}`; the `x-vercel-signature` header. Labels and descriptions are our own
words.

## Signing in

**An access token**: in Vercel, **Account Settings** → **Tokens** → **Create Token**, with the scope of the team (or
your own account) and an end date. It is sent as a bearer token. For a team's projects, also give the team's id
(**Team Settings** → **General** → **Team ID**): it goes with every call as `teamId`.

## Actions

- **Find deployments** (`list_deployments`): newest first, of one project, to `production` or `preview`, in states
  (`READY`, `ERROR`, `BUILDING`, `QUEUED`, `CANCELED`...), from a branch or since a time; each with `url` (without
  `https://`), `inspectorUrl`, `state`, `target`, `creator`, `meta` (for a Git deployment `githubCommitMessage`,
  `githubCommitRef`, `githubCommitAuthorName`...) and `errorMessage`. Every page, up to 500.
- **Get a deployment** (`get_deployment`): by its id or address, with its `alias` list, `readyState` and error.
- **Cancel a deployment** (`cancel_deployment`): one still building or queued.
- **Find projects** (`list_projects`): all, or those whose name holds a word; each with its `framework` and `link`
  (the repository). Every page, up to 500.
- **Who the token belongs to** (`get_user`).

## Triggers

- **A deployment** (`deployment`): each deployment event Vercel sends - `deployment.succeeded` and
  `deployment.error` when none are named; also `deployment.created`, `deployment.canceled`, `deployment.promoted`,
  `deployment.rollback` - for all projects or those named. A run gets `{type, id, createdAt, payload}`; the payload
  has `deployment` (`id`, `name`, `url`, `meta`), `links` (`deployment`, `project`), `target` (`production`, or
  null for a preview), `project.id` and `user.id`. Turning the workflow on adds a webhook to the account with the
  workflow's address and keeps the secret Vercel makes for it; each delivery's `x-vercel-signature` (the HMAC-SHA1
  of the body with that secret) is checked; turning it off removes the webhook. Account webhooks need Vercel's Pro
  or Enterprise plan.

## Not done

- Making deployments from files, promoting and rolling back, domains, DNS, environment variables, logs and the
  other event kinds (domains, projects, firewall): the trigger passes them on when named, but the app gives no
  actions for them yet.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a project's failed production
deployments over two pages, a deployment by its id, a build cancelled, projects found by name, the token's user, a token
without access, and the trigger: a signed delivery run, one signed with another secret refused, an event of another kind
passed, the webhook added for one project and removed.

```sh
openduct app check apps/vercel --bar 80
openduct app test apps/vercel
```
