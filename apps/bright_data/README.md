# Bright Data

Public web data through [Bright Data](https://brightdata.com): a public web page fetched, a search
engine's results as data, and records from its ready-made scrapers of well-known sites (profiles, products, posts,
reviews, places) - for price checks, lead lists, monitoring a competitor's pages, or fresh pages for an AI step.

Written by hand, in our own words, from the API descriptions Bright Data's reference pages carry (each page holds its
endpoint as OpenAPI 3.0.1; read 2026-11-28, Bright Data's pages, no open licence named, nothing copied):
[Web Unlocker](https://docs.brightdata.com/api-reference/rest-api/unlocker/unlock-website),
[SERP API](https://docs.brightdata.com/api-reference/rest-api/serp/serp-api), the Scraper API's
[synchronous](https://docs.brightdata.com/api-reference/scrapers/synchronous-requests) and
[asynchronous](https://docs.brightdata.com/api-reference/rest-api/scraper/asynchronous-requests) requests,
[progress](https://docs.brightdata.com/api-reference/scrapers/management-apis/monitor-progress),
[download](https://docs.brightdata.com/api-reference/scrapers/delivery-apis/download-snapshot),
[cancel](https://docs.brightdata.com/api-reference/scrapers/management-apis/cancel-snapshot),
[snapshots](https://docs.brightdata.com/api-reference/scrapers/management-apis/get-snapshots) and the
[dataset list](https://docs.brightdata.com/api-reference/marketplace-dataset-api/get-dataset-list). We found no one
description of the whole API to download.

## Signing in

- **An API key** (`bright_data`): in Bright Data, **Account settings** has the API keys
  (<https://brightdata.com/cp/setting/users>). It is sent as a bearer token.
  Fetching pages and search results each go through a **zone** made in Bright Data's control panel
  (<https://brightdata.com/cp/zones>): one of the Web Unlocker kind, one of the SERP API kind. Put their names in
  the credential (`unlocker_zone`, `serp_zone`), or name a zone in the step. The scrapers need no zone.

## Actions

- **Fetch a web page** (`unlock_page`, the default): the page's `status_code`, `headers` and `body` - HTML, or
  Markdown with `data_format: markdown`; from a country, and opened in a browser first (`render`) if asked.
- **Get a search engine's results** (`search_engine_results`): give the search's own address (such as
  `https://www.google.com/search?q=pizza&hl=en&gl=us`); the answer holds `general`, `organic` (each result with its
  `rank`, `title`, `link` and `description`) and the page's other parts.
- **Scrape with a ready-made scraper** (`scrape`): `records` for the pages or names given, by the scraper's
  `dataset_id`. Work over a minute carries on at Bright Data: `records` is then empty and `snapshot_id` says which
  collection to check and download.
- **Start a collection** (`start_collection`): many pages at once; gives the `snapshot_id`. With `endpoint`, Bright
  Data sends the records to that address when done (a workflow's webhook address).
- **Check a collection** (`get_collection_progress`): `status` is starting, running, ready, failed or canceled.
- **Download a collection's records** (`download_collection`): each record of its own; one not ready yet fails the
  step in Bright Data's words, to try again later.
- **Cancel a collection** (`cancel_collection`), **List a scraper's collections** (`list_collections`) and **List
  the datasets** (`list_datasets`), whose `id` is what a scraper is asked by.

A record's fields are each scraper's own. Starting and canceling a collection are writes: a preview shows them and
does not send them. The others change nothing, so a preview runs them for real - and each is billed by Bright Data.

## Triggers

- **A collection is ready** (`collection_ready`): each collection of a scraper that has become ready, looked for
  every 5 minutes. The first look notes what is there and runs nothing.

## Not done

- Bright Data's own delivery to a webhook as a trigger (its deliveries carry the header the collection was started
  with, not a signature): take them with a webhook trigger of the workflow, or use **A collection is ready**.
- A page as a picture (`data_format: screenshot`), pages fetched later (`async`), inputs uploaded as a CSV file,
  delivery to cloud storage, records as CSV or NDJSON, Scraper Studio, the Browser API, proxies, and making zones.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference with made-up pages and records (`tests/`): every action, a zone named in
the step, a scrape that carries on (202), a download that is not ready (202), a wrong key refused (401, both kinds of
answer), an input refused (400), and the trigger's first poll and a collection become ready - each refusal in the words
the reference gives.

```sh
openduct app check apps/bright_data --bar 80
openduct app test apps/bright_data
```
