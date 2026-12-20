# TikTok

Videos and photos on [TikTok](https://www.tiktok.com): posted to your profile - from an address, or a run's file -
after TikTok's check of what the account may post, or sent to your TikTok inbox as drafts you finish in the TikTok
app; a post's status; your profile and your public videos read; and a run for each new video.

## Read this first: TikTok's audit

TikTok's Direct Post reference says:

> Note: All content posted by unaudited clients will be restricted to private viewing mode. Once you have
> successfully tested your integration, to lift the restriction on content visibility, your API client must undergo
> an audit to verify compliance with our Terms of Service.

and refuses a direct post from such an app to a public account with
`unaudited_client_can_only_post_to_private_accounts` ("Unaudited clients can only post to a private account. The
publish attempt will be blocked when calling /publish/video/init/."). Its Content Sharing Guidelines add that an app
that has not been audited lets at most 5 users post in 24 hours, each account set to private when it posts, and
posts only as `SELF_ONLY` (seen by the account's owner alone). The same guidelines say what an audited app must be:
one "intended for a wide audience, not limited to internal groups/private use", and "A utility tool to help upload
contents to the account(s) you or your team manages" is named as not acceptable.

So with an app of your own at TikTok, the posting actions (**Post a video from an address**, **Post a video file**,
**Post photos**) post only private posts to a private account. To publish for others to see, use the inbox actions:
TikTok sends the video or photos to your TikTok inbox as a draft, and you finish and post it in the TikTok app.

## Source

Written by hand from TikTok for Developers' documentation (<https://developers.tiktok.com/doc>), read on 2026-12-13
from the Internet Archive's copies (<https://web.archive.org>) of late November and early December 2026, as the site
itself was not reachable from where this was written. The pages, by their "Last updated" dates: Content Posting API
*Get Started - Direct Post*, *Direct Post*, *Upload*, *Photo*, *Query Creator Info*, *Get Post Status*, *Media
Transfer Guide* and *Content Sharing Guidelines*; Display API *Get User Info*, *List Videos* and *Video Object*;
*Scopes Reference*, *Rate Limits* and *Error Handling*; Login Kit *Web*, *Get User Access Token* and *Refresh User
Access Token* (August to November 2026; each named with its date at the top of `app.yaml`). Labels and descriptions
are written for OpenDuct.

## Signing in

**Connect TikTok** (`tiktok`), through an app of your own at TikTok for Developers:

1. At <https://developers.tiktok.com>, sign in, open **Manage apps** and register an app (a web app).
2. Add the products **Login Kit**, **Content Posting API** (and, in it, turn on **Direct Post** to post to your
   profile) and **Display API**. In **Scopes**, add `user.info.basic`, `user.info.profile`, `user.info.stats`,
   `video.list`, `video.publish` and `video.upload` - TikTok reviews scopes before they can be used.
3. In Login Kit's settings, add the redirect URI shown in the credential's form in OpenDuct
   (`https://<your studio>/oauth/callback`). TikTok takes only a static https address, with no query and no `#`.
4. To post from addresses (videos or photos TikTok fetches), add the domain or URL prefix they are on to the app's
   **URL properties** and verify it (a domain by a signature in its DNS records): TikTok fetches only from those,
   over https and with no redirect (`url_ownership_unverified` otherwise).
5. Copy the app's **Client key** and **Client secret** from its credentials: give the client key as the credential's
   **Client ID**, and the secret as its **Client secret**. Then press **Connect** and allow it at TikTok.

The token lasts 2 hours and is renewed with the refresh token, which lasts 180 days and which TikTok replaces at
each renewal; OpenDuct keeps the newest. After 180 days without use, connect again.

## Actions

- **Get what you may post** (`get_creator_info`): the account's nickname and name, who it may post for
  (`privacy_level_options`), whether comments, duets and stitches are off in its settings, and its longest video.
- **Post a video from an address** (`post_video_from_url`), **Post a video file** (`post_video_file`), **Post photos**
  (`post_photos`, up to 35, one of them the cover): each asks what the account may post first, as TikTok requires
  before a direct post, and stops there when TikTok says the account cannot post more for now. Who sees the post
  (`privacy_level`) is required and has no default, as TikTok's guidelines ask: one of the account's options.
  Comments, duets and stitches stay off unless allowed. A post that promotes your own business (`your_brand`, shown
  as *Promotional content*), another brand (`branded_content`, *Paid partnership*; not with `SELF_ONLY`), or is
  AI-generated, says so. Each gives the publish id and the account's nickname and name, to show where it went.
- **Send a video to your TikTok inbox** (`upload_draft_from_url`, the default), **Send a video file to your TikTok
  inbox** (`upload_draft_file`), **Send photos to your TikTok inbox** (`upload_photos_draft`): a draft, finished
  and posted by you in the TikTok app from its inbox notification. At most 5 drafts may wait in 24 hours.
- **Get a post's status** (`get_post_status`): by the publish id - still being taken, waiting in the inbox, posted,
  or failed with TikTok's reason; and the post's id once it is public and past TikTok's moderation (usually within a
  minute, at times hours). A workflow that needs to know waits a while and asks.
- **Get your profile** (`get_user_info`): open id, name and picture; with the bio, link, username, verified mark and
  numbers when asked. The credential's **Check** asks it.
- **List your videos** (`list_videos`): your public videos, newest first, up to 20 a page, with their numbers.

A video file is sent whole, in one request: TikTok takes a file of up to 64 MB so, and a run's file is at most 10 MB.

## Triggers

- **A new video of yours** (`new_video`): each new public video on your profile, asked every 15 minutes. The first
  look only notes the videos already there.

## Not done

- What TikTok's guidelines ask of the screen a person posts from - showing the account's nickname, checking the
  video's length against `max_video_post_duration_sec`, a preview, and the consent line "By posting, you agree to
  TikTok's Music Usage Confirmation" - is the workflow's to show (an approval step), not this app's.
- Videos sent in several chunks (over 64 MB), cancelling a post, editing or deleting posts (`video.manage`),
  comments, and TikTok's Content Posting webhooks.
- The sign-in sends PKCE (`code_challenge`), which TikTok's pages ask of desktop and mobile apps; whether TikTok's
  web sign-in takes it without fault is not tested.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-13): `tests/`, with made-up data in the shapes of the
documentation's examples - what the account may post, a video posted from an address and from a file (the upload
address asked for, the bytes sent with their range), photos posted, three drafts sent to the inbox, a post's status
failed and public, the profile, the videos over two pages, the trigger, and refusals in TikTok's words (an app not
audited posting for everyone, a day's posts used up, a scope not granted). The sign-in's own requests
(`client_key` in the sign-in address and the token form) are tested in the engine's tests, not against TikTok.

```sh
openduct app check apps/tiktok --bar 80
openduct app test apps/tiktok
```
