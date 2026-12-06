# Blotato

Social posts through [Blotato](https://www.blotato.com): a post published or scheduled to your connected accounts
(X, Instagram, LinkedIn, Facebook, TikTok, Pinterest, Threads, Bluesky, YouTube and more), videos and pictures made
from its templates, text read from sources, and how posts did.

## Signing in

- **An API key** (`blotato`): at <https://my.blotato.com/settings/api>, generate or copy the key (API access is part
  of Blotato's paid plans). It is sent as the `blotato-api-key` header.

## How a post is published

1. **List accounts** (`list_accounts`) gives each connected account's id; a Facebook or LinkedIn page, or a Pinterest
   board, has an id of its own (`list_subaccounts`, `list_facebook_pages`, `list_linkedin_pages`,
   `list_pinterest_boards`).
2. A picture or video is first brought to Blotato by its web address (**Bring media in**, `upload_media`); the
   answer's `url` goes in the post.
3. **Publish or schedule a post** (`create_post`) sends it - now, at `scheduled_time`, or in the next free slot. A
   platform that needs more than its name takes a `target` record with its `targetType`, as Blotato's reference
   gives it: `{targetType: facebook, pageId: ...}`, `{targetType: pinterest, boardId: ...}`,
   `{targetType: youtube, title: ..., privacyStatus: public, shouldNotifySubscribers: true}`, TikTok's privacy
   settings.
4. **Get a post's status** (`get_post`) says `published` (with `publicUrl`) or `failed` (with `errorMessage`).

## Actions

- Posts: `create_post`, `get_post`, `list_posts`, `upload_media`.
- Accounts: `list_accounts`, `list_subaccounts`, `list_pinterest_boards`, `list_facebook_pages`,
  `list_linkedin_pages`.
- Schedule: `list_scheduled_posts`, `get_scheduled_post`, **Move a scheduled post** (`reschedule_post`), **Cancel a
  scheduled post** (`delete_scheduled_post`), `list_schedule_slots`, `find_next_slot`.
- Videos and pictures: **Make a video or picture from a template** (`create_visual`), `get_visual`,
  `delete_visual`, `list_templates`.
- Sources: **Read a source's text** (`extract_source`), `get_source`.
- Numbers: `get_analytics_summary`, `search_published_posts`, `get_post_analytics`, `get_credits`.

## Triggers

None: the API has no webhooks. A post's outcome is asked for with **Get a post's status**.

## Source

Facts (host, paths, fields, sign-in) from Blotato's own API description, <https://backend.blotato.com/openapi.json>
("Blotato API" 2.0.0, OpenAPI 3.0.3, fetched 2026-11-28; no licence stated, so the labels and descriptions here are
our own words), and its help pages on authentication and errors (<https://help.blotato.com>, read 2026-11-28).
Written by hand after `openduct app from-openapi` showed the operations.

## Not done

- Uploading a file itself (`/media/uploads`: an upload address the bytes are put to, a raw body): media is brought
  in by its web address.
- **Make a video or picture from a template** with neither a prompt's inputs nor inputs of your own: the
  description asks for `inputs` even when empty, and a step leaves an empty record out of the body.
- Several statuses or platforms at once in **List posts** (a list in the query, sent once for each value): one of
  each.
- Direct messages and their automations, comments, conversations, changing a scheduled post's text, making and
  changing schedule slots, Slack, Discord and Google Business listings, buying credits, the account itself
  (`/users/me`, whose answer holds the API key).
- A template's own fields: the description leaves them open, so **List templates** promises only the id.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description, with made-up values; the two refusals' words are those
Blotato's error reference lists (<https://help.blotato.com/support/errors>), in the description's error shape.

```sh
openduct app check apps/blotato --bar 80
openduct app test apps/blotato
```
