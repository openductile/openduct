# Visualping

The pages you watch with [Visualping](https://visualping.io) - a rival's prices, a supplier's terms, a council's
notices: what changed and Visualping's own summary of it, each page's settings and history, a check run at once, and a
run for each change found.

## Source

Written by hand from Visualping's API reference - the one its help centre gives as the API docs
(<https://help.visualping.io/en/articles/4442433>):
<https://github.com/webmonitoring/visualping-api-skill/blob/develop/reference/api-reference.md>, read on 2026-12-04:
the bearer API key; `GET https://account.api.visualping.io/describe-user`; `GET /v2/jobs/{jobId}`; `POST
/v2/jobs/report-page`; `POST /v2/jobs/launch`. Labels and descriptions are our own words.

## Signing in

**An API key**: in Visualping, **Settings** → **Developer** → **Create API Key** (only a business account's admins see
the page), with its scope, access level and end date; it is shown once. It is sent as a bearer token. A business
account's calls name the workspace: **Your account and workspaces** gives each one's id.

## Actions

- **Your account and workspaces** (`get_account`): the key's user and each workspace's `id`, `name` and time zone.
- **Recent checks and changes** (`list_changes`): the latest checks across a workspace, newest first, up to 100 -
  `jobId`, `description` (the page's name), `url`, `screenshotLogCreated`, `changeDetectionLevel` (`important`,
  `regular`, `minor-threshold`, `minor-importance`, `none`, or none for a first check), `aiOutput.changeSummary`
  (Visualping's words for what changed), `matchedKeywords`, and with `include_errors` the failed checks'
  `errorMessage`.
- **Get a watched page** (`get_job`): its address, name, mode, how often it is checked (`interval`, minutes), the last
  and next check, `history` and `changes` (each with `PercentDifference`, `englishSummary` and `htmlDiffUrl`).
- **Check pages now** (`run_now`): one job, several, or every active one of the workspace; `try_only` says how many
  credits it would take without checking.

## Triggers

- **A change on a watched page** (`new_change`): each important or regular change in a workspace's checks, asked for
  every 15 minutes; minor changes, checks with no change and first checks start nothing. The first poll only notes
  what is there.

## Not done

- Listing, adding, changing and deleting watched pages, labels and saved settings: the reference does not show what
  those calls answer.
- Visualping's webhook alerts: their body and any signature are not in the reference; the trigger asks instead.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - the account and its workspace, a
workspace's latest checks, a watched page with its last change, two pages checked at once, a revoked key, and a poll
that runs one new change and passes a check with no change and one seen before.

```sh
openduct app check apps/visualping --bar 80
openduct app test apps/visualping
```
