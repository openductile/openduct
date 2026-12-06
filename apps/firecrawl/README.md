# Firecrawl

Web pages read as clean text, questions asked of a page, web search, whole sites crawled, and facts pulled out of
pages as records, with [Firecrawl](https://www.firecrawl.dev).

Written by hand from Firecrawl's own API description, `api-reference/v2-openapi.json` of
<https://github.com/firecrawl/firecrawl-docs> at commit `129d70cc7ccbc0c2bb35017d44d4e37f06620815` (API v2, OpenAPI
3, fetched 2026-11-28), and its API reference, <https://docs.firecrawl.dev/api-reference/v2-introduction>. The
repository names no licence, so the labels and descriptions are our own words.

## Signing in

- **An API key** (`firecrawl`): at [firecrawl.dev](https://www.firecrawl.dev), **API Keys** gives a key (`fc-...`).
  It is sent as `Authorization: Bearer`. Each page read spends credits.

## Actions

- **Read a web page** (`read_page`, the default): as Markdown, or as a summary, HTML, its links, its pictures or a
  screenshot (`formats`, a list; a plain name such as `markdown` is sent as Firecrawl's `{type: markdown}`).
- **Ask a web page a question** (`ask_page`): one question, answered from the page.
- **Search the web** (`search`) and **the news** (`search_news`): results with titles and descriptions, and each
  page's text too if `read_pages` is true.
- **List a site's pages** (`map_site`): their addresses, quickly.
- **Crawl a site**: `start_crawl` sets it going and gives an id; `get_crawl` says how it is coming on (`scraping`,
  `completed`, `failed`); `list_crawl_pages` gives every page of a finished crawl; `cancel_crawl` stops one.
- **Read many pages**: `start_batch`, then `get_batch`.
- **Pull facts out of pages**: `start_extract` (a prompt, a JSON Schema, or both; `https://example.com/*` for a
  whole site), then `get_extract` for the record once `completed`.
- **Look up credits** (`get_credits`).

A crawl, a batch and an extraction take a while: a workflow starts one, waits (a wait step, or a loop until its
status is completed), and then reads the result. Or give `webhook_url` - a workflow's plain webhook trigger - and
Firecrawl calls it when the work is done.

Reading, asking, searching and mapping change nothing anywhere, so a preview runs them for real (and spends
credits); starting a crawl, a batch or an extraction is shown in a preview and not sent.

## Not done

- Triggers of this app's own: Firecrawl's calls are for one crawl or batch each (given with `webhook_url`), not for
  the account.
- Files uploaded to be read (`/parse`, multipart), steps taken on a page before reading (clicks, typing), browser
  sessions, the agent, monitors of changing pages, and the research, developer and government searches.
- Structured records from one page in one request (the description gives no answer field for them): **Pull facts
  out of pages** does it as a job.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API description with made-up values (`tests/`): each action, a finished crawl's
pages over two answers, no credits (402) and too many requests (429).

```sh
openduct app check apps/firecrawl --bar 80
openduct app test apps/firecrawl
```
