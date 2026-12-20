# NewsAPI

[News API](https://newsapi.org) finds news articles: today's top headlines by category or source, a search of
articles by words, dates, language and site, and the sources there are.

## Source

Written by hand from News API's documentation (v2), read on 2026-12-19: Authentication
(<https://newsapi.org/docs/authentication>), Everything (<https://newsapi.org/docs/endpoints/everything>), Top
headlines (<https://newsapi.org/docs/endpoints/top-headlines>), Sources
(<https://newsapi.org/docs/endpoints/sources>) and Errors (<https://newsapi.org/docs/errors>). Labels and
descriptions are our own words.

## Signing in

Get an API key at newsapi.org (**Get API Key**). It is sent in the `X-Api-Key` header, never in the address.

## Actions

- **Top headlines** (`top_headlines`): by `country` or `category`, or by `sources`, or matching `q`. News API does
  not take `sources` together with `country` or `category`. Its page on top headlines lists `us` as the country.
- **Search news articles** (`search`): `GET /v2/everything` - `q` (a phrase in quotes, `+must`, `-not`, `AND`, `OR`,
  `NOT`), `search_in`, `sources`, `domains`, `exclude_domains`, `from`, `to`, `language`, `sort_by` (the newest first
  when empty).
- **List sources** (`list_sources`): by category, language or country. What Check asks.

The two article lists read every page, 100 articles each and 5 pages at most, until News API's `totalResults` is
reached. With `page_size` (how many) or `page` (which page) they read that one page.

## Limits

- An article's `content` is its first 200 characters, as News API gives it.
- How far back a search reaches depends on the News API plan (`from` and `to` default to the oldest and newest it
  allows).
- A refusal says News API's `message`; its `code` (`apiKeyInvalid`, `rateLimited`, `parametersMissing`, ...) is not
  in the step's words.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds a search, a search over two pages, the top headlines, the sources and a refusal (401), with made-up
articles at example addresses in the shapes the documentation gives. The documentation's pages show no example
answers, so the refusal's words are an example in its `{status, code, message}` shape.

```sh
openduct app check apps/newsapi --bar 80
openduct app test apps/newsapi
```
