# Threads

Posts on [Threads](https://www.threads.com) as yourself: text, a picture, a video or a carousel - made ready on
Threads, then published - replies, reposts and deletes; your posts, replies and mentions read, with their insights
and your account's; your publishing quota; and a run for each new mention or reply.

## Source

Written by hand from Meta's Threads API documentation (<https://developers.facebook.com/documentation/threads>),
each page read on 2026-12-13: *Get started*, *Create an app*, *Get access tokens*, *Long-lived tokens*, *Posts*,
*Create posts*, *Reference: Publishing*, *Delete posts*, *Reposts*, *Retrieve posts*, *Reference: User*, *Replies
and conversations*, *Insights*, *Reference: Insights*, *Mentions*, *Troubleshooting* and *Webhooks*. Labels and
descriptions are written for OpenDuct.

## Signing in

**A token from your Threads app** (`threads`). Threads signs in through an app of your own at Meta:

1. At <https://developers.facebook.com>, create an app with the **Access the Threads API** use case, and add the
   permissions it uses: `threads_basic`, `threads_content_publish`, `threads_delete`, `threads_manage_insights`,
   `threads_manage_mentions`, `threads_manage_replies` and `threads_read_replies`.
2. In the use case's **Settings**, find the **Threads app ID** and **Threads app secret**. Copy the secret.
3. Make your Threads account a tester: **App roles → Roles → Add People → Threads Tester**, then accept the
   invitation on Threads, under **Account Settings → Website permissions**. A tester may grant the app its
   permissions while the app is in development; anyone else needs the app reviewed and published by Meta.
4. Get a Threads user access token for your account with those permissions: with the **Graph API Explorer**, as
   Meta's pages suggest while testing, or through the **Authorization Window**
   (`https://threads.com/oauth/authorize`) and the code's exchange, as *Get access tokens* shows. This token is
   short-lived: it lasts an hour.
5. Give the token and the app secret to the credential, and press **Check** within the hour.

The first time it is used, the credential trades that token for a long-lived one (60 days, `th_exchange_token`, with
the app secret); it then refreshes that one every 30 days (`th_refresh_token`), so it keeps working while the
credential is used at least once in 60 days. Meta's grant of the permissions lasts 90 days, and a refresh renews it
only for a public profile: a private profile grants them again (a new token) every 90 days. To start over with a new
token, make a new credential.

## Actions

- **Post** (`post`, the default): text (up to 500 characters), with a picture or a video by its public address, a
  link preview, a topic, or a quote of a post; who may reply limited if asked. Threads makes the post ready first
  (asked at once, then once a minute for up to five minutes, as Threads asks), then it is published. Gives the
  post's id.
- **Reply to a post** (`reply`): to any post or reply by its id, text with a picture or a video.
- **Prepare a carousel picture or video** (`prepare_carousel_item`) then **Post a carousel** (`post_carousel`): 2 to
  20 pictures and videos as one post.
- **Delete a post** (`delete_post`), **Repost a post** (`repost`).
- **Get your profile** (`get_profile`): the account's id, username, name, picture and biography. The credential's
  **Check** asks it.
- **List your posts** (`list_posts`), **List your replies** (`list_my_replies`): newest first, up to 100 a page,
  between two dates if given.
- **List a post's replies** (`list_replies`): the direct replies, or the whole conversation; with who wrote each,
  what it answers and whether it is hidden.
- **List your mentions** (`list_mentions`): public posts that mention you, up to 100.
- **Get a post's insights** (`post_insights`) and **Get your account's insights** (`account_insights`): views,
  likes, replies, reposts, quotes, shares; the account's followers and profile views day by day.
- **Get your publishing quota** (`publishing_limit`): posts, replies and deletes of the last 24 hours against
  Threads' limits (250 posts, 1,000 replies, 100 deletes).

The actions that need the account's id (posting, mentions, the account's insights and quota) ask for it first
(`GET /me`).

## Triggers

- **A new mention** (`new_mention`): each new public post that mentions you, from the last day's mentions, asked
  every 10 minutes. It needs your Threads user id: **Get your profile** gives it.
- **A new reply to a post** (`new_reply`): each new reply at any depth of a post's conversation, asked every 10
  minutes.

The first look of each only notes what is there. Until Meta approves the app for advanced access to
`threads_manage_mentions`, Threads gives only mentions made by the app's Threads Testers.

## Not done

- **Connect** (signing in through Threads' page from OpenDuct): Threads' own trade of a short-lived token for a
  long-lived one, and its refresh, are not OAuth 2.0's refresh, which is all a sign-in at the vendor does - so a
  Connect would end after an hour. The token is given instead.
- Threads' webhooks (replies, mentions, publish, delete): Meta sends them only to an app in Live mode (or, for a tech
  provider, with advanced access) of a verified business, and for all fields only after App Review; the triggers ask
  instead.
- Hiding replies and approving pending ones, polls, GIFs, spoilers, ghost posts, location tags, keyword search,
  profile discovery of other accounts, and the follower demographics and link clicks of the account's insights.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-13): `tests/`, with made-up data in the shapes of the
documentation's examples - a text post (ready at once) and a video post (ready a minute later), a reply with a
picture, a carousel item made ready and a carousel posted, a post deleted and reposted, the profile, posts over two
pages, your replies, a post's replies, mentions, a post's and the account's insights, the publishing quota, both
triggers, a video Threads could not fetch, and a refused token in Meta's words. The sign-in's trade and refresh are
not part of the recordings: what they send was checked, without sending it, with `openduct app try`.

```sh
openduct app check apps/threads --bar 80
openduct app test apps/threads
```
