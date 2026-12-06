# ContentStudio

Social media posts in [ContentStudio](https://contentstudio.io): writing, scheduling and approving posts across a
workspace's social accounts, with its campaigns, labels, content categories, media and team.

Hosts, paths and fields come from ContentStudio's own API description, <https://api.contentstudio.io/api-docs.json>
(ContentStudio API v1 1.0.0, fetched 2026-11-28). It names the "ContentStudio API License" (the vendor's terms and
conditions), not an open licence, so its wording is not reused: the labels and descriptions here are our own.
Written by hand from it. The vendor's API guide: <https://api.contentstudio.io/>.

## Signing in

- **An API key** (`contentstudio`): in ContentStudio, **Settings → API Keys**, generate a key (it starts `cs_`). It
  goes on each request as the `X-API-Key` header. Each request about a workspace uses one API credit of the plan.

Most actions name a workspace by its id: **List workspaces** gives the ids.

## Actions

- **Look up the key's user** (`get_me`), **List workspaces** (`list_workspaces`), **List social accounts**
  (`list_accounts`), **List team members** (`list_team_members`), **Look up the plan's limits** (`get_limits`).
- Posts: **List posts** (`list_posts`), **Look up a post** (`get_post`), **Create a post** (`create_post`: scheduled,
  queued or a draft, with pictures or a video by address), **Change a post** (`update_post`), **Delete a post**
  (`delete_post`), **Approve or reject a post** (`review_post`), **List a post's comments** (`list_post_comments`),
  **Comment on a post** (`add_post_comment`).
- Organising: **List campaigns** (`list_campaigns`), **Create a campaign** (`create_campaign`), **List labels**
  (`list_labels`), **Create a label** (`create_label`), **List content categories** (`list_content_categories`),
  **List media** (`list_media`).
- **Pause posting** (`pause_posting`) and **Resume posting** (`resume_posting`) for a whole workspace.

## Triggers

- **A post reaching a status** (`post_status`): each post of a workspace that comes to `published`, `failed`,
  `under_review`, `scheduled`, `draft` or `rejected`, asked for every five minutes. It asks for posts dated in the
  last thirty days (the description does not say which of a post's dates `date_from` reads, nor the order of the
  list), so a post dated longer ago than that is not seen.

## Not done

- ContentStudio's webhooks (`post.published`, `post.failed` and the rest): they are signed as Standard Webhooks -
  HMAC-SHA256 over `{webhook-id}.{webhook-timestamp}.{body}`, with the key the Base64-decoded part of the secret
  after `whsec_`, the signature given as `v1,<signature>` entries - and an app's webhook check can neither put a
  header's value in what is signed nor decode the secret. The trigger polls instead.
- A post's settings for one platform (`platform_overrides`, YouTube and Google Business options, a first comment,
  repeats, approval workflows), uploading media (a multipart form), and the description's other operations (391 in
  all): analytics, the inbox, automations, AI images, videos and carousels, share links, brand knowledge.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the description's requests and answers (`tests/`), the refusals in the words its examples
give ("Unauthorized", "Validation failed" with the field's own message), with made-up people on reserved domains.

```sh
openduct app check apps/contentstudio
openduct app test apps/contentstudio
```
