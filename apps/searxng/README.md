# SearXNG

Searches through your own [SearXNG](https://docs.searxng.org) instance: it asks many search engines at once and
gives their results together, so the searches are not tied to you or your company - for a research agent that
should not leave a trail with a search provider, or a workflow that watches the news.

Source: SearXNG's search API page, <https://docs.searxng.org/dev/search_api.html>, and its result types
(`dev/result_types`), documentation version 2026.12.3, read 2026-12-03. The page does not list the JSON answer's
keys: the results are read from its `results` list, each with the fields of SearXNG's main result type. Written by
hand.

## Before it answers: JSON turned on

An instance answers in JSON only when its `settings.yml` allows it - `json` added under `search: formats:` beside
`html`. Otherwise every search is refused with 403. Many public instances do not allow it: this app is for your
own.

If the instance's limiter (bot protection) is on, add OpenDuct's address to `pass_ip` in its `limiter.toml`, so its
searches are not taken for a bot's.

## Where it reaches

Each instance has its own address, given in the credential - such as `http://searxng.internal:8080`. An address
on the local network is reached only when OpenDuct is started with **`--allow-private-network`**
([connectors](../../docs/connectors.md#this-machines-own-network)).

## Signing in

- **Its address, and a user name and password if a proxy in front asks for one** (`searxng`): SearXNG itself asks
  for nothing. When a proxy in front of it asks for a user name and password (basic authentication), give them too.

## Actions

- **Search** (`search`): one page of results, best first, each with its title, address, the text the engine shows,
  the engines that found it and when it was published, when known - from the categories you name (general, news,
  science, it...), in a language, from the past day, month or year.

## Tested

Not run against a live account; tested against recorded exchanges.

```sh
openduct app check apps/searxng
openduct app test apps/searxng
```
