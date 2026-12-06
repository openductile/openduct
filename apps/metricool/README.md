# Metricool

Social posts through [Metricool](https://metricool.com): scheduled on a brand's networks at a time set, their
publishing status, and the posts published with their likes, comments, shares and views.

## Source

Written by hand from Metricool's
[Basic Guide for API Integration](https://help.metricool.com/basic-guide-for-api-integration-abetz) and
[Common questions and errors when using the API](https://help.metricool.com/common-questions-and-errors-when-using-the-api-8x9nq),
and its API description (<https://app.metricool.com/resources/apidocs/index.html>, `swagger.json` version 2.0.0), read
on 2026-12-04. Labels and descriptions are our own words.

## Signing in

**An API token, your user id and a brand** (`metricool`). Metricool's API comes with its **Advanced** and **Custom**
plans. In Metricool, **Account Settings → API** gives the token; open the brand and read `userId` and `blogId` from
the page's address (`...?blogId=00000&userId=0000000`). One credential is one brand: make one for each brand.

## Actions

- **List my brands** (`list_brands`): each brand's id (`blogId`), name, time zone and its connected accounts.
- **Schedule a post** (`create_post`, the default): its text, networks (`facebook`, `instagram`, `threads`,
  `twitter`, `linkedin`, `tiktok`, `pinterest`, `youtube`, `gmb`, `bluesky`), a local time and its time zone, and
  pictures or a video as public addresses that do not run out (Metricool copies them; a private or short-lived address
  is skipped, and the post goes out without it). It is published by itself; `draft: true` saves it as a draft to
  finish in Metricool. Instagram and TikTok posts need their accounts connected for publishing in Metricool.
- **Get a scheduled post** (`get_post`): each network's `status` (`PENDING`, `PUBLISHING`, `PUBLISHED`, `ERROR`,
  `AWAITING_CONFIRMATION`), its `publicUrl` once published, and `detailedStatus` when it failed.
- **List published posts** (`list_published_posts`): one network's posts (`facebook`, `instagram`, `threads` or
  `twitter`) between two local times, each with `text`, `link`, `published`, and the same numbers on every network:
  `likes` (Facebook's reactions), `comments` (replies), `shares` (with reposts and retweets) and `views` (impressions).

## Triggers

None: a workflow on a schedule reads what it needs (see the actions above).

## Not done

- Changing or deleting scheduled posts, the list of scheduled posts (its answer is not described), approvals, the
  inbox, ads, competitors, and the other networks' published posts (their answers are not described, or count other
  things: Pinterest's saves and clicks are in its own app).
- Refusals: Metricool documents no refusal body; a refusal gives its status and what the answer says.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - the brands, a post scheduled on
two networks with a picture, its status, Facebook and Threads posts published, and a refused token.

```sh
openduct app check apps/metricool --bar 80
openduct app test apps/metricool
```
