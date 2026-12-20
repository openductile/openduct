# Podcast Index

[Podcast Index](https://podcastindex.org) is an open directory of podcasts: podcasts searched by words, looked up
by id or feed address, the ones trending, a podcast's episodes, one episode, and the newest episodes of all.

## Source

Written by hand from Podcast Index's API description (OpenAPI, "PodcastIndex.org API" 1.12.1,
<https://podcastindex-org.github.io/docs-api/pi_api.json>, shown at <https://podcastindex-org.github.io/docs-api/>),
read on 2026-12-19. Labels and descriptions are our own words.

## Signing in

Sign up at <https://api.podcastindex.org> for an **API key** and its **secret**. Every request carries four headers:
`User-Agent`, `X-Auth-Key` (the key), `X-Auth-Date` (the time, in whole seconds) and `Authorization`, the SHA-1 of
the key, the secret and that time run together, in hex. The secret itself is never sent.

## Actions

- **Search podcasts** (`search_podcasts`): by words in the title, author or owner.
- **Look up a podcast** (`get_podcast`, by id) and **Look up a podcast by its feed** (`get_podcast_by_url`).
- **Trending podcasts** (`trending_podcasts`): by language and category. What Check asks.
- **Episodes of a podcast** (`episodes_by_feed`): one id or several separated by commas, `since` a time.
- **Look up an episode** (`get_episode`).
- **The newest episodes of all podcasts** (`recent_episodes`): `before` is an episode's id, to walk back.

Times are seconds since 1970 (`datePublished`). No list has pages: `max` says how many, up to 1000.

## Limits

- **The time is worked out twice.** The date header and the signature must hold the same time, and the format
  works each header out on its own, with no way to work a value out once for both. Both take the start of the
  current minute (Podcast Index takes a time within 3 minutes), so they differ only when a minute turns between
  the two; that request is refused with 401, and a step's `retry` sends it again.
- **Parameters with no value** - `fulltext` (texts whole, not cut to 100 words), `clean` (no explicit podcasts),
  `newest`, `similar` - are not sent: Podcast Index asks for the name alone, and the format sends a name only with
  a value. Descriptions therefore come cut to 100 words.
- Adding a feed and notifying the index of a change (which need a key with write access), value blocks, live
  items, soundbites and the statistics are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action and two refusals (401, a text, and 400, `{status, description}`: both
the description's own examples), with made-up podcasts at example addresses shaped as the description's schemas.
The recordings do not pin the two time headers, which change with the clock; the signature was compared once with
one worked out by hand for the same key, secret and time.

```sh
openduct app check apps/podcast_index --bar 80
openduct app test apps/podcast_index
```
