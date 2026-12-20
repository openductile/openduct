# Mastodon

Posts on [Mastodon](https://joinmastodon.org), on any server: written as yourself - with pictures or a video, a
content warning, a visibility, as a reply - deleted, boosted and favourited; your home timeline, an account's posts,
your notifications and a search read; and a run for each new mention or notification.

## Source

Written by hand from Mastodon's documentation (<https://github.com/mastodon/documentation>, shown at
<https://docs.joinmastodon.org>), read on 2026-12-13: the pages *statuses API methods*, *media API methods*,
*timelines API methods*, *accounts API methods*, *search API methods*, *notifications API methods*, *OAuth API
methods*, *OAuth Scopes*, *OAuth Tokens*, *Guidelines and best practices*, *Getting started with the API* and *Rate
limits*, and the entities *Status*, *MediaAttachment*, *Notification* and *Error*. The names of the settings pages
below are those of Mastodon's own interface (<https://github.com/mastodon/mastodon>: `config/navigation.rb` and the
English locale files), read the same day. Labels and descriptions are written for OpenDuct.

## Signing in

Each credential names its server: give its address, such as `https://mastodon.social`. Every request goes there.

**An access token** (`mastodon`), the quicker way:

1. Sign in to your server on the web, and open **Preferences → Development → New application**.
2. Give it an **Application name** (such as OpenDuct). Leave the **Redirect URI** as it is.
3. Under **Scopes**, tick `read:accounts`, `read:notifications`, `read:search`, `read:statuses`,
   `write:favourites`, `write:media` and `write:statuses` - or fewer, for less.
4. Save it, open it, and copy **Your access token**. Give it, with your server's address, to the credential.

**Connect at your server** (`mastodon_oauth`), to sign in through your server's own page instead of copying a token:

1. As above, open **Preferences → Development → New application** and give it a name.
2. As its **Redirect URI**, give the callback address shown in the credential's form in OpenDuct
   (`https://<your studio>/oauth/callback`).
3. Tick the same scopes as above - all seven, as Connect asks for them all.
4. Save it, open it, and copy its **Client key** and **Client secret**. Give them, with your server's address, to
   the credential, then press **Connect** and allow it on your server's page.

Neither token runs out: Mastodon's tokens last until they are deleted or revoked (**Preferences → Authorized apps**,
or **Regenerate access token** on the application's page).

## Actions

- **Post** (`post`, the default): text, pictures or a video uploaded before (their ids, separated by commas), who
  sees it (`public`, `unlisted`, `private` for followers only, `direct` for those mentioned), a content warning shown
  before it, a reply (the post's id), a language. Gives the post's id, link and text. Each try of the step carries
  the same `Idempotency-Key` header (as every app action's write does), which Mastodon documents for this request
  and keeps for an hour: a step tried again posts once.
- **Schedule a post** (`schedule_post`): the same, published by your server at a time at least 5 minutes ahead.
  Gives the scheduled post's id and time.
- **Upload a picture or video** (`upload_media`): a run's file, with a description for those who cannot see it and a
  focal point; then asked every 5 seconds, up to 5 minutes, until the server has processed it (it answers 206 until
  then), as the media page says. Gives the id to post it with.
- **Delete a post** (`delete_post`): one of your own, its pictures or video deleted at once if asked.
- **Boost a post** (`boost`) and **Favourite a post** (`favourite`): by its id.
- **Get your account** (`get_my_account`): the account signed in as - its id, handle and counts. The credential's
  **Check** asks it.
- **List your home timeline** (`home_timeline`), **List an account's posts** (`account_posts`): newest first, up to
  40 a page, the next page from the `Link` header; replies or boosts left out if asked, or only an account's posts
  with pictures, or with a hashtag.
- **Search** (`search`): accounts, posts and hashtags. Posts are found by their words only on servers with full-text
  search.
- **List your notifications** (`list_notifications`): of the kinds asked, up to 80 a page.

## Triggers

- **A new mention** (`new_mention`): each new post that mentions you, a reply among them, with its id to reply to.
- **A new notification** (`new_notification`): each new notification of the kinds given (all when none are).

Both ask every 5 minutes for the notifications after the newest one seen (`since_id`); the first look only notes
what is there.

## Not done

- Listing, changing or cancelling scheduled posts, polls, quotes, edits, and bookmarks, pins and mutes.
- Push notifications (Web Push) and the streaming API: the triggers ask instead.
- Registering the application from OpenDuct (`POST /api/v1/apps`): it is made on the server's Development page.
- Servers older than 4.3.0 take no PKCE in their sign-in page (Mastodon added it in 4.3.0); Connect sends it, and
  whether an older server ignores it is not tested. An access token works on any.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-13): `tests/`, with made-up data in the shapes of the
documentation's examples - a post with a picture and a content warning, a reply signed in through Connect, a post
scheduled, a video uploaded and waited on (202, then 206, then its address), a post deleted, boosted and favourited,
the account, the home timeline over two pages, an account's posts, a search, notifications of two kinds, each
trigger, and refusals in Mastodon's words (a post with nothing in it, a revoked token).

```sh
openduct app check apps/mastodon --bar 80
openduct app test apps/mastodon
```
