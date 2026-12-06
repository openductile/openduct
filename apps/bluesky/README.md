# Bluesky

Posts on [Bluesky](https://bsky.app): written as yourself - a reply too, to continue a thread - deleted, and an
account's posts and profile read, with likes, reposts and replies.

## Source

Written by hand from Bluesky's developer documentation (<https://github.com/bluesky-social/bsky-docs>: the pages
*Get Started*, *Posts* and *Rate Limits*, shown at <https://docs.bsky.app>) and the lexicons
`com.atproto.server.createSession`, `com.atproto.repo.createRecord` and `com.atproto.repo.deleteRecord`
(<https://github.com/bluesky-social/atproto>) and `app.bsky.feed.post`, `app.bsky.feed.getAuthorFeed`,
`app.bsky.feed.defs` and `app.bsky.actor.getProfile` (<https://github.com/bluesky-social/bsky>), read on 2026-12-04.
Labels and descriptions are our own words.

## Signing in

**A handle and an app password** (`bluesky`): in Bluesky, **Settings → Privacy and security → App passwords → Add
App Password**. Give your handle (such as `ana.bsky.social`) and that app password - never your own password. Each
action that writes signs in first (Bluesky gives a token that lasts minutes), then writes: Bluesky allows an account
30 sign-ins in 5 minutes and 300 a day, so a workflow should post at most a few dozen times a day. Reading posts and
profiles uses Bluesky's public service and needs no sign-in.

Accounts hosted by Bluesky (`bsky.social`) only: an account on a server of its own is not reached.

## Actions

- **Post** (`post`, the default): up to 300 characters (longer text is cut), in a language if given. As a reply: the
  post replied to (its `uri` and `cid`, which every post's result gives) and the thread's first post as its root, so
  a long note goes out as a numbered thread, each part a reply to the one before. Gives the new post's `uri`, `cid`
  and `link`.
- **Delete a post** (`delete_post`): one of your own, by its `uri`.
- **List an account's posts** (`list_posts`): newest first, up to 100 a page and four pages, each with its text, when
  it was written, likes, reposts, replies, quotes and link; reposts are marked.
- **Get an account's profile** (`get_profile`): name, description, and numbers of followers, follows and posts.

## Triggers

- **A new post by an account** (`new_post`): each new post by the account given - yours, or one you follow for
  news - asked every 10 minutes from Bluesky's public service, with its text, counts and link. The first look only
  notes the posts already there. Tested with recorded exchanges only (added 2026-12-04).

## Not done

- Links and mentions made clickable (Bluesky marks them by their byte positions in the text, as "facets"): a link in a
  post shows as text. Pictures, link cards, quotes, likes, reposts and follows.
- Signing in with OAuth (Bluesky's needs proof-of-possession tokens).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a post, the next part of a thread
as a reply, a post deleted, an account's posts and profile, and a refused app password in Bluesky's words.

```sh
openduct app check apps/bluesky --bar 80
openduct app test apps/bluesky
```
