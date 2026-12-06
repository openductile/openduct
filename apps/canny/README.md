# Canny

Feedback boards in [Canny](https://canny.io): posts (feature requests, bug reports) found, read, created, moved to
another status and commented on, the votes on them and who asked, and a run for each new post, vote, comment or
status change.

## Source

Written by hand from Canny's API reference, <https://developers.canny.io/api-reference>, read on 2026-12-04:
authentication (the secret `apiKey` in each request's JSON body; every request a POST), skip and cursor paging,
boards, posts (list, retrieve, create, change status), portal comments, users, votes (`v2/votes/list`), webhooks and
their event types, and the `{error}` refusals. Labels and descriptions are our own words.

## Signing in

**A secret API key**: in Canny, **Settings** → **API** → copy the secret API key. It goes in each request's body, as
Canny asks. **Webhook token** (only for the trigger): any long random text of your choice; it goes after the
webhook's address as `?token=...`.

## Actions

- **List boards** (`list_boards`).
- **Find posts** (`find_posts`): by board, words, status, author or tags; newest first, or by score, trend or status
  change; up to 1,000.
- **Get a post** (`get_post`): with its author's name and email, board, category, status, score and tags.
- **Create a post** (`create_post`): on a board, for an author (a Canny user's id), with custom fields.
- **Change a post's status** (`change_status`): `open`, `under review`, `planned`, `in progress`, `complete` or
  `closed`, with a comment, and an email to the voters when asked.
- **Comment on a post** (`add_comment`): a comment, an internal note (by an admin) or a reply.
- **List a post's votes** (`list_votes`): each voter's name, email and id in your product; up to 1,000.
- **Get a user** (`get_user`): by Canny id, your product's id, or email.

## Triggers

- **A post, vote, comment or status change** (`event`): by default `post.created` and `vote.created`. Set it up in
  Canny: **Settings** → **API** → **Webhooks**, add the workflow's address followed by `?token=` and the credential's
  webhook token. Canny signs its webhooks with Standard Webhooks (the message id in the signed text and a `whsec_`
  key), which this trigger cannot check; the token in the address must match instead, and a workflow can read the
  post back by its id (Get a post) before it trusts what was sent.

## Not done

- Changelog entries, companies, tags, categories, opportunities, roadmaps, Autopilot, deleting and merging.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - boards, posts found, a post read,
created, planned and commented on, a post's votes, a user found by email, a refusal in Canny's words, a new post
delivered with its token, one without it refused, and one of an event not asked for.

```sh
openduct app check apps/canny --bar 80
openduct app test apps/canny
```
