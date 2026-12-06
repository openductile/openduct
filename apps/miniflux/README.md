# Miniflux

Your [Miniflux](https://miniflux.app) reader: articles unread, starred or found by words - of a feed, a category or
all, newest first - marked read or starred, the feeds and categories with their unread counts, a feed subscribed to,
and a run for each new article.

## Source

Written by hand from Miniflux's REST API reference, `internal/api/README.md` in `github.com/miniflux/v2` (read on
2026-12-04; linked from <https://miniflux.app/docs/api.html>). Labels and descriptions are our own words.

## Signing in

Your Miniflux's address with `/v1` (`https://reader.example.com/v1`) and either an API key (**Settings → API Keys**,
`miniflux_api_key`) or your user name and password (`miniflux_password`; refused when local sign-in is turned off).

## Actions

- **List articles** (`list_entries`): unread or read, starred, of a feed or category, published after a time (seconds
  since 1970), or with words in them; newest first unless said; up to 10 pages of 100.
- **Mark articles read or starred** (`mark_entries`).
- **List feeds** (`list_feeds`): failing ones first, with their parsing errors.
- **List categories** (`list_categories`): with `feed_count` and `total_unread`.
- **Subscribe to a feed** (`subscribe`): Miniflux reads the feed before answering; gives `feed_id`.

## Triggers

- **A new article** (`new_entry`): every 5 minutes, each article that arrived (of a category, or all) among the
  newest 100. Articles there before the workflow was turned on start nothing.

## Not done

Users, API keys, changing or removing feeds and categories, refreshing, one article's changes, enclosures, sharing,
OPML import and export, integrations.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a week's unread articles, an
unknown key (refused), articles marked read, the feeds with a password sign-in, the categories, a feed subscribed to,
and the trigger's run for a new article.

```sh
openduct app check apps/miniflux --bar 80
openduct app test apps/miniflux
```
