# Lemmy

Posts on a [Lemmy](https://join-lemmy.org) instance and the communities it follows: searched for words, listed by
community, read, and posts and comments written as you.

## Source

Written by hand from Lemmy's API client and types for Lemmy 0.19
(<https://github.com/LemmyNet/lemmy-js-client>, branch `release/v0.19`: `src/http.ts`, `src/other_types.ts`,
`src/types`; documented at <https://join-lemmy.org/api/>), read on 2026-12-04. Lemmy 0.19's API is at
`<instance>/api/v3`. Labels and descriptions are our own words.

## Signing in

**An instance's address, and your user name and password there for writing** (`lemmy`): the address of the instance
to ask, such as `https://lemmy.example`. Reading needs nothing more. Posting and commenting sign in with your user
name (or email) and password first, then write: use an account made for the purpose, with no two-factor sign-in.

What an instance knows is its own communities and those its members follow: a search on one instance does not see
every Lemmy post. Ask a large instance, or one whose communities you care about.

## Actions

- **Search posts** (`search_posts`, the default): posts holding some words (in titles only, if asked), across what
  the instance knows or in one community, newest first or by score; up to 50.
- **List a community's posts** (`list_posts`): by community name (`selfhosted`, or `selfhosted@lemmy.example` for one
  on another instance).
- **Get a post** (`get_post`): by its id on this instance.
- **Post in a community** (`create_post`): by the community's name; a title, and a link or text.
- **Comment on a post** (`create_comment`): by the post's id here, or a reply to one of its comments.

Each post comes with its `title`, `url` (the link it shares), `body`, `link` (the post itself), `community` and
`author` (as `name@instance`), `published`, `score` and `comments`.

## Triggers

- **A new post with some words** (`new_post`): a search for the words, asked every 10 minutes; each new post runs once,
  oldest first. The first poll notes what is there and runs nothing.

## Not done

- Lemmy 1.0's API (`/api/v4`), mentions of your user name in comments, votes, private messages, moderation, and
  pictures uploaded to the instance.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a search, a community's posts, a
post, a post and a comment written after signing in, a refused password, and the trigger.

```sh
openduct app check apps/lemmy --bar 80
openduct app test apps/lemmy
```
