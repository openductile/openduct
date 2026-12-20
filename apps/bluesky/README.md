# Bluesky

Posts on [Bluesky](https://bsky.app): written as yourself, with links that can be clicked and a link card - a reply
too, to continue a thread - deleted, and an account's posts and profile read, with likes, reposts and replies.

## Source

Written by hand from Bluesky's developer documentation (<https://github.com/bluesky-social/bsky-docs>: the pages
*Get Started*, *Posts* and *Rate Limits*, shown at <https://docs.bsky.app>) and the lexicons
`com.atproto.server.createSession`, `com.atproto.repo.createRecord` and `com.atproto.repo.deleteRecord`
(<https://github.com/bluesky-social/atproto>) and `app.bsky.feed.post`, `app.bsky.feed.getAuthorFeed`,
`app.bsky.feed.defs` and `app.bsky.actor.getProfile` (<https://github.com/bluesky-social/bsky>), read on 2026-12-04.
Links and cards from the page *Links, mentions, and rich text* and the lexicons `app.bsky.richtext.facet`,
`app.bsky.embed.external` and `com.atproto.repo.uploadBlob`, read on 2026-12-19.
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
  - **Links.** On Bluesky an address in a post's text is plain text unless the post says where it is. Each
    `http://` and `https://` address in the text is marked as a link, so it can be clicked (`links: false` leaves
    them as text). A full stop, comma or closing bracket after an address is not part of it.
  - **A link card.** With `card_url` the post shows a card under its text, as other networks make from a page.
    Bluesky reads nothing from the page: the card shows the `card_title` and `card_description` given here (a `web`
    step reads a page's own), and the picture given as `card_image`. With a card, the address need not be in the
    text.
- **Upload a picture** (`upload_image`): a run's picture (JPEG, PNG or WebP, at most 1,000,000 bytes - the `picture`
  step makes one smaller) put on your account for a card; give its result to **Post** as `card_image` in the same
  run, since Bluesky deletes a picture no post uses.
- **Delete a post** (`delete_post`): one of your own, by its `uri`.
- **List an account's posts** (`list_posts`): newest first, up to 100 a page and four pages, each with its text, when
  it was written, likes, reposts, replies, quotes and link; reposts are marked.
- **Get an account's profile** (`get_profile`): name, description, and numbers of followers, follows and posts.

## Triggers

- **A new post by an account** (`new_post`): each new post by the account given - yours, or one you follow for
  news - asked every 10 minutes from Bluesky's public service, with its text, counts and link. The first look only
  notes the posts already there. Tested with recorded exchanges only (added 2026-12-04).

## Not done

- Mentions (`@handle`) and hashtags made clickable: they show as text. A card's title and picture read from the page
  by the action itself. Pictures and video in a post, quotes, likes, reposts and follows.
- Signing in with OAuth (Bluesky's needs proof-of-possession tokens).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a post, the next part of a thread
as a reply, a post deleted, an account's posts and profile, and a refused app password in Bluesky's words.

Links and cards (added 2026-12-19): two addresses in text holding an accent and an emoji, each placed by the text's
UTF-8 bytes (the positions worked out apart from OpenDuct); links turned off; a card with and without a title; a
picture uploaded, one too large refused unsent, and a card with its picture.

```sh
openduct app check apps/bluesky --bar 80
openduct app test apps/bluesky
```
