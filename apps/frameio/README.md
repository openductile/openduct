# Frame.io

Video review in [Frame.io](https://frame.io) (the V4 API): accounts, workspaces, projects and files, the comments on a
file with their timecodes, comments added, and a run for each new comment, upload or other event of a workspace.

## Source

Written by hand from Frame.io's V4 developer pages, <https://developer.frame.io/platform/v4/llms.txt>, read on
2026-12-04: Authentication (Adobe IMS), List accounts, List workspaces, List projects, Show file, List comments, Show
comment, Create comment, Create and Delete webhook, and the Webhooks guide (events, payload, the `X-Frameio-Signature`
check); Adobe IMS endpoints from
<https://developer.adobe.com/developer-console/docs/guides/authentication/UserAuthentication/ims>. Labels and
descriptions are our own words.

## Signing in

- **Sign in with Adobe (Frame.io)**: for accounts administered in the Adobe Admin Console, or Frame.io accounts that
  switched to Adobe sign-in. Whoever adds the credential makes an **OAuth Web App** credential in the
  [Adobe Developer Console](https://developer.adobe.com/console) with the Frame.io API, the redirect address shown in
  the credential's form, and the scopes `openid email profile offline_access additional_info.roles`, and types its
  client ID and secret into the credential. Your first account's id is kept when you sign in; actions take another
  account's id when given.
- **A server-to-server credential**: an OAuth Server-to-Server credential of the Adobe Developer Console (Admin
  Console accounts only), with the account's id; it acts as a service account.
- **A legacy developer token**: for accounts not yet on Adobe sign-in (developer.frame.io → Tokens), with the
  account's id. Frame.io calls these a step on the way; Adobe sign-in is the lasting one.

## Actions

- **List accounts** (`list_accounts`), **List workspaces** (`list_workspaces`), **List projects** (`list_projects`).
- **Get a file** (`get_file`): name, type, size, status, project and its link in Frame.io.
- **List a file's comments** (`list_comments`): oldest first, with timecodes (such as `00:00:12:05`) and who wrote
  them, or their replies; up to 1,000. **Get a comment** (`get_comment`).
- **Comment on a file** (`add_comment`): at a timecode when given; `<@someone@example.com>` mentions a person.

## Triggers

- **A new comment, upload or other event in a workspace** (`event`): by default `comment.created`; others such as
  `comment.completed`, `file.ready`, `file.versioned` or `share.viewed` when named. Turning the workflow on adds a
  webhook to the workspace (Frame.io gives its signing secret then, which is kept), and turning it off deletes it.
  Each delivery is checked: `X-Frameio-Signature` must be `v0=` and the HMAC-SHA256 of
  `v0:<X-Frameio-Request-Timestamp>:<body>`, sent within 5 minutes. A run gets the event's `type` and `resource`
  (its id and kind); read the comment or file by that id.

## Not done

- Uploads, folders, version stacks, shares, collections, metadata, custom actions, and changing or deleting comments.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - accounts, workspaces over two
pages, projects, a file, a file's comments, a comment read and one added, a refusal in Frame.io's words, a signed new
comment, a forged one refused, an event not asked for, a comment marked done, and the webhook added and deleted.io
account.

```sh
openduct app check apps/frameio --bar 80
openduct app test apps/frameio
```
