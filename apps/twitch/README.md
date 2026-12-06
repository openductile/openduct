# Twitch

A [Twitch](https://www.twitch.tv) channel: whether it is live and with what title, its subscribers and their tiers,
and messages sent to its chat.

## Source

Written by hand from the [Twitch API reference](https://dev.twitch.tv/docs/api/reference/) (read as markdown on
2026-12-04: Get Streams, Get Users, Get Broadcaster Subscriptions, Send Chat Message), its
[guide](https://dev.twitch.tv/docs/api/guide/) (pages and refusals), and the pages on
[getting tokens](https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/) and
[validating them](https://dev.twitch.tv/docs/authentication/validate-tokens/), read the same day. Labels and
descriptions are our own words.

## Signing in

**Sign in with Twitch** (`twitch`), as the channel's own account. Once, the installation's admin registers an
application in the [Twitch developer console](https://dev.twitch.tv/console/apps) (category: Application
Integration, client type Confidential), with OpenDuct's callback address (`https://<your studio>/oauth/callback`) as
its OAuth redirect URL, and enters its client id and secret under **Settings → App sign-ins → Twitch**. Scopes:
`channel:read:subscriptions` (subscribers) and `user:write:chat` (chat messages). Once signed in, Twitch's validation
answer gives the account's id and login and the client id that every request carries.

Twitch asks applications that keep a sign-in to validate its token every hour, so that one disconnected by its owner
stops at once. OpenDuct validates it when signing in and renews it when it runs out; a token disconnected in between
is refused at its next use, and the credential must be connected again.

## Actions

- **Is a channel live** (`get_stream`, the default): yours, or another by login name. `live` is false when it is not;
  when it is, the stream's `title`, `game_name`, `viewer_count`, `started_at`, a 1280x720 `thumbnail_url` and the
  channel's `link`.
- **Get a Twitch user** (`get_user`): by login name (yourself when empty): id, display name, description, created.
- **List my subscribers** (`list_subscribers`): every subscriber of an affiliate or partner channel, with their
  `tier` (`1000`, `2000`, `3000`), plan, and whether it was a gift and from whom; every page.
- **Send a chat message** (`send_chat_message`): up to 500 characters, in your chat or another channel's, as you. A
  message Twitch drops (slow mode, followers only, the same text twice within 30 seconds) is refused with its reason.

## Triggers

- **I went live** (`went_live`): asked every 2 minutes; each stream runs once, with its title, game, picture and the
  channel's link.
- **A new subscriber** (`new_subscriber`): asked every 10 minutes; each subscriber not seen before, or whose tier
  changed. The first poll notes who subscribes already and runs nothing. A subscriber who renews each month is not new.

## Not done

- **Twitch's EventSub webhooks.** Twitch signs each delivery with HMAC-SHA256 over the message id, its timestamp and
  the body, and confirms a new subscription with a challenge sent in the body. OpenDuct's webhook triggers sign over
  the body, a time, the address and the method, not a header's own value: the triggers poll instead.
- Clips, videos, polls, predictions, channel points, moderation, raids, and changing the channel's title or game.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a live channel and an offline one,
a user, subscribers over a last empty page, a chat message sent and one dropped, a refused scope, and both triggers.

```sh
openduct app check apps/twitch --bar 80
openduct app test apps/twitch
```
