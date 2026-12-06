# Brave Search

Search the web through [Brave Search](https://brave.com/search/api/)'s own index: web pages, news, images and
videos, search suggestions and spelling, and page text made ready for an AI step - for research, lead lists,
monitoring a name in the news, or answers from fresh sources.

Written by hand, in our own words, from Brave's own reference of each endpoint,
<https://github.com/brave/brave-search-skills> at commit 62793e0c49ed (MIT licence; `skills/web-search`,
`news-search`, `images-search`, `videos-search`, `suggest`, `spellcheck`, `llm-context`), and from its
[API reference](https://api-dashboard.search.brave.com/api-reference/web/search/get) and
[rate limiting guide](https://api-dashboard.search.brave.com/documentation/guides/rate-limiting) (read 2026-11-28)
for how a refusal is laid out. We found no OpenAPI description to download.

## Signing in

- **An API key** (`brave_search`): at <https://api-dashboard.search.brave.com>, subscribe to a plan and make a key
  under **API Keys**. It is sent in the `X-Subscription-Token` header. Brave's plans are by kind: web, news, image,
  video search and page text for AI are in the **Search** plan; suggestions and spelling each have a plan of their
  own, so a key answers only for the plans its account has.

## Actions

- **Search the web** (`web_search`, the default): up to 20 results a page, from a country and language, of a past
  day, week, month or year, with extra pieces of text and a Goggle (your own ranking) if asked; `offset` asks a
  later page (0 to 9).
- **Search the web, with every kind of result** (`web_search_in_full`): the whole answer - `web`, `news`, `videos`,
  `discussions`, `faq`, `infobox`, `locations` and `query` (with the search as corrected).
- **Search the news** (`news_search`): up to 50 articles, each with its outlet (`profile`) and age.
- **Search images** (`image_search`): up to 200; `properties.url` is the image itself.
- **Search videos** (`video_search`): up to 50, each with its length, views and maker (`video`).
- **Suggest searches** (`suggest`): what completes the words typed so far.
- **Check a search's spelling** (`check_spelling`): `corrected` is the search as Brave would spell it, empty when
  there is nothing to correct.
- **Get page text for an AI step** (`get_context_for_ai`): `grounding.generic` holds, for each page, its address,
  title and the pieces of text that answer the search, cut to the sizes asked; `sources` says more of each page.

None changes anything, so a preview runs it for real. Each is one request of the plan; a search with no results gives
none, not a failure.

## Triggers

- **A new news article** (`new_news_article`): each article of the past day for `q`, asked for every hour; each look
  is one request. The first look notes what is there and runs nothing.

## Not done

- Brave's AI answers (the Answers plan), places and their descriptions, and rich results (weather, stocks, sports)
  asked with a callback key.
- Where the search is from as headers (`X-Loc-Lat`, `X-Loc-Long` ...): `country` says the country.
- Searching by POST, several Goggles at once, and the suggestions' and spelling's other options.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference with made-up results (`tests/`): every action, a search with no results, a
request over the plan's rate refused (429, with the code `RATE_LIMITED` the API reference names; it shows no wording for
a refusal's detail, so none is recorded), and the trigger's first poll and a new article.

```sh
openduct app check apps/brave_search --bar 80
openduct app test apps/brave_search
```
