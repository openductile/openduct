# Tavily

Web search made for AI steps, with [Tavily](https://tavily.com): results with the part of each page that answers, a
short answer with its sources, pages read as text, sites crawled and mapped, and research reports.

Written by hand from Tavily's own API description,
<https://docs.tavily.com/documentation/api-reference/openapi.json> (Tavily Search and Extract API 1.0.0, OpenAPI
3.0.3, fetched 2026-11-28), and its API reference,
<https://docs.tavily.com/documentation/api-reference/introduction>. The description states no licence, so the labels
and descriptions are our own words.

## Signing in

- **An API key** (`tavily`): at [app.tavily.com](https://app.tavily.com), the API keys give a key (`tvly-...`), with
  free credits each month. It is sent as `Authorization: Bearer`. Each request spends credits; an advanced search or
  reading costs more than a basic one.

## Actions

- **Search the web** (`search`, the default): the best pages for a question, each with its title, address, the part
  that answers (`content`) and how well it fits (`score`). News or finance only, a stretch of time, some sites only
  or never, and each page's whole text if asked.
- **Answer a question from the web** (`answer`): a short answer written from what the search finds, with its
  `sources`.
- **Read web pages** (`read_pages`): the text of up to 20 pages by their addresses; those that could not be read
  come apart, in `failed_results`.
- **Crawl a site** (`crawl_site`): the text of the pages found from a starting page, steered by plain words.
  **List a site's pages** (`map_site`): their addresses only.
- **Research**: `start_research` sets a report going (it takes minutes); `get_research` says how it is coming on
  and, once `completed`, gives the report (`content`) and its sources. A workflow waits between the two (a wait step,
  or a loop until the status is completed).
- **Look up usage** (`get_usage`).

Searching, answering, reading and mapping change nothing anywhere, so a preview runs them for real (and spends
credits); crawling and starting research are shown in a preview and not sent.

## Not done

- A research report streamed as it is written, with files given to it, or shaped by a schema.
- Feedback on a search, the request logs, and an organisation's usage across keys.
- Pictures with their descriptions, favicons, and Tavily's automatic choice of settings.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API description with made-up values (`tests/`): each action, a report still being
written (202), a key refused (401) and a plan's limit reached (432).

```sh
openduct app check apps/tavily --bar 80
openduct app test apps/tavily
```
