# Coolify

[Coolify](https://coolify.io), the self-hostable platform for deploying apps, on Coolify Cloud or your own server:
applications listed and read, a deployment started (by application or tag) or an application restarted, and
deployments followed.

## Source

Written by hand from Coolify's API documentation, <https://coolify.io/docs/api-reference/authorization> and the
endpoint pages it lists, and its OpenAPI description (`openapi.yaml` in coollabsio/coolify), read on 2026-12-04.
Labels and descriptions are our own words.

## Signing in

- **API token**: in Coolify, **Keys & Tokens** → **API tokens** → create one for the team, with read permission (and
  deploy, to deploy and restart). Send it whole, as Coolify shows it (`3|...`). On your own Coolify, an
  administrator must first turn API access on.
- **Your own Coolify** (optional): its API address, such as `https://coolify.example.com/api/v1`; Coolify Cloud when
  empty.

## Actions

- **List applications** (`list_applications`): all, or those with a tag - each with `uuid`, `name`, `fqdn`,
  `status`, `git_repository`, `git_branch` and `build_pack`.
- **Get an application** (`get_application`).
- **Deploy** (`deploy`): the resources given by uuid (several separated by commas), or everything with a tag;
  `force` rebuilds without the cache, `cancel_previous` (`queued` or `building`) cancels older deployments of the
  same application. Gives each `deployment_uuid`.
- **Restart an application** (`restart_application`): without building again.
- **Get a deployment** (`get_deployment`): its `status`, `commit`, `commit_message`, application and server.
- **List an application's deployments** (`list_deployments`): 10 unless more are asked for.

## Not done

- Creating and changing applications, databases and services, environment variables, servers and projects.
  Coolify's own notifications (Settings → Notifications) are not received here.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with a made-up shop - the applications with a tag, one
on a Coolify of one's own, a deployment started, an application restarted, a deployment read, the latest deployments,
and a token without access.

```sh
openduct app check apps/coolify --bar 80
openduct app test apps/coolify
```
