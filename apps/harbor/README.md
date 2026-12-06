# Harbor

Your own [Harbor](https://goharbor.io) container registry: projects, repositories and images (artifacts) with their
vulnerability scan results, a scan started, and a run for each image pushed or scan finished.

## Source

Written by hand from Harbor's API v2.0 description, the `swagger.yaml` in its repository
(<https://github.com/goharbor/harbor/blob/main/api/v2.0/swagger.yaml>), read on 2026-12-04: HTTP basic sign-in,
`/projects`, `/projects/{project}/repositories`, `/projects/{project}/repositories/{repository}/artifacts`, one
artifact, its scan, paging (`page`, `page_size` up to 100) and the `{errors: [{code, message}]}` refusals. The
webhook's events and body are from [Configure Webhooks](https://goharbor.io/docs/2.13.0/working-with-projects/project-configuration/configure-webhooks/).
Labels and descriptions are our own words.

## Signing in

- **Address**: your Harbor's, such as `https://registry.example.com`.
- **A user, or better a robot account**: in Harbor, the project → **Robot Accounts** → **New Robot Account**, with
  *List* and *Read* on repositories and artifacts (and *Create* on scan, to start scans). Its name looks like
  `robot$ci-reader`; its secret is the password.
- **Webhook token** (only for the trigger): any long random text of your choice, entered as the webhook's Auth Header.

## Actions

- **List projects** (`list_projects`): all you can see, or those whose name holds the words given.
- **List a project's repositories** (`list_repositories`): most recently changed first; full names like `shop/storefront`.
- **List a repository's images** (`list_artifacts`): newest push first, with tags and the scan overview - its status,
  the worst severity, and the count of each severity under `summary.summary` (`Critical`, `High`, `Medium`, `Low`).
  The overview is keyed by the report's type, `application/vnd.security.vulnerability.report; version=1.1`.
- **Get an image** (`get_artifact`): by tag or digest, with the same scan overview.
- **Scan an image** (`scan_artifact`): starts a vulnerability scan with the project's scanner.

A repository may be named with or without its project (`shop/storefront` or `storefront`); a name with a slash is
encoded as Harbor asks.

## Triggers

- **An image pushed or scanned** (`event`): each event a project's webhook sends - by default `PUSH_ARTIFACT` and
  `SCANNING_COMPLETED`. Set it up in Harbor: the project → **Webhooks** → **New webhook**, notify type *http*, payload
  format *Default*, the workflow's address as the Endpoint URL, the credential's webhook token as the **Auth Header**,
  and the events. Harbor signs nothing: it sends the Auth Header as the `Authorization` header, which must equal the
  token; a delivery without it is refused.

## Not done

- The vulnerability list of one image (its report's shape is not in the API description), the system-wide Security
  Hub, SBOMs, replication, retention, quotas and registering webhooks from here.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - projects, repositories, images
with their scan overviews, one image in a repository whose name has a slash, a scan started, a refusal in Harbor's
words, a finished scan delivered with its token, one refused without it, and one of an event not asked for.

```sh
openduct app check apps/harbor --bar 80
openduct app test apps/harbor
```
