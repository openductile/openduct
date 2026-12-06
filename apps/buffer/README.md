# Buffer

Social posts in [Buffer](https://buffer.com): find your organizations and their channels, and add a post to a
channel's queue, schedule it for a time, share it now, or keep it as a draft.

## Source

Written by hand from Buffer's API docs (<https://developers.buffer.com>: getting started, authentication, API
standards, the GraphQL reference, and the guides to organizations, channels, scheduled and draft posts), read
2026-12-04. Labels and descriptions are our own words.

## Signing in

An API key from **Settings → API** in Buffer (<https://publish.buffer.com/settings/api>), sent as
`Authorization: Bearer <key>`. A key acts for its account in every organization the account belongs to.

## Actions

- **List organizations** (`list_organizations`): each one's id and name.
- **List channels** (`list_channels`): an organization's channels - id, name, display name, network (`service`) and
  whether the queue is paused.
- **Create a post** (`create_post`): text on one channel, `mode` `addToQueue` (the default), `shareNext`,
  `shareNow`, or `customScheduled` with `due_at` (the mode, when a time is given and no mode); `draft` keeps it as a
  draft (not published until scheduled); `needs_approval` sends it for approval where the channel's posting policy
  asks for it; `reminder` makes it a notification for someone to publish by hand. A post Buffer refuses - a limit
  reached, a field it does not take - fails the step with Buffer's message.

## Triggers

None.

## Not done

- Pictures, videos and links attached to a post, threads, the networks' own settings (a first comment, a Pinterest
  board), ideas, tags, and editing or deleting posts.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): made-up values in the shape Buffer's reference and guides give.

```sh
openduct app check apps/buffer --bar 80
openduct app test apps/buffer
```
