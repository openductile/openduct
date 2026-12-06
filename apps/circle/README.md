# Circle

A [Circle](https://circle.so) community's posts, comments, spaces and members, through Circle's Admin API: posts
listed (newest, or by likes), read and written, comments read, members listed, found and invited - such as a weekly
email of the community's best posts, or each new customer invited into the right spaces.

## Source

Written by hand from Circle's Admin API V2 description, <https://api-headless.circle.so/api/admin/v2/swagger.yaml>
(shown at <https://api-headless.circle.so/?urls.primaryName=Admin+API+V2>), and the Admin API quick start,
<https://api.circle.so/apis/admin-api/quick-start>, read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

**An Admin API token**: in Circle, **Settings → Developers → API tokens**, create a token of the type **Admin V2**.
It can read and change the whole community: keep it to workflows that need it. Circle offers the Admin API on its
plans for businesses; a community without it is refused with "The community is not eligible for admin API v2
access."

## Actions

- **List posts** (`list_posts`, the default): the community's or one space's posts, newest first (or by likes, oldest,
  alphabetical, latest changed), published ones unless a status is given; each with its likes, comments, author, space
  and link; up to 1,000.
- **Get a post** (`get_post`), **Write a post** (`create_post`: a title and text, each line a paragraph, in a posts
  space, published or as a draft, as a member when their email is given).
- **List comments** (`list_comments`): on a post, or in a space.
- **List spaces** (`list_spaces`): where a space's id comes from.
- **List members** (`list_members`), **Find a member by email** (`find_member`), **Invite a member** (`invite_member`:
  into spaces and space groups, with member tags; Circle's welcome email unless told not to).

## Triggers

- **A new post** (`new_post`), in the community or one space, asked every 5 minutes.

## Not done

- Events, courses, chat messages, member tags and access groups managed, paywalls and charges, and the Headless
  Member API (which acts as one member).
- Circle's own webhooks are part of its workflows, set up in Circle with no signature an app could check; the trigger
  asks instead.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - posts over two pages, a post read
and written, comments, spaces, members listed, found and invited, a new post polled, and a refusal in Circle's words.

```sh
openduct app check apps/circle --bar 80
openduct app test apps/circle
```
