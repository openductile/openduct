# Crawl4AI

Web pages read in a real browser by your own [Crawl4AI](https://docs.crawl4ai.com) server (its Docker image) and
given back as Markdown - pages whose content scripts build, such as many pricing pages, included.

## Source

Written by hand from Crawl4AI's self-hosting guide, <https://docs.crawl4ai.com/core/self-hosting/> (read 2026-12-04),
and the server it describes (unclecode/crawl4ai, `main`: `deploy/docker/server.py` and `schemas.py`, Apache-2.0):
`POST /md` with its `MarkdownRequest`, behind `Authorization: Bearer <CRAWL4AI_API_TOKEN>`. The labels and
descriptions are our own words.

## Signing in

**The server's API token** (`crawl4ai`): the token the server was started with (`CRAWL4AI_API_TOKEN`), and the
server's address (`http://crawl4ai.internal.example:11235` - 11235 is the image's port). It is sent as
`Authorization: Bearer <token>`. A server on another machine of your own network is reached only when OpenDuct was
started with `--allow-private-network`.

## Actions

- **Read a page as Markdown** (`get_markdown`, the default): one page opened in the server's browser, given back as
  `markdown` - its main content (`fit`, the default), all of it (`raw`), or the parts a `query` matches (`bm25`, or
  `llm`, with the model the server is set up with). `fresh`, a text that changes (the day, say), reads the page anew
  rather than from the server's cache.

## Triggers

None.

## Not done

- Crawling many pages at once (`/crawl`) and its job queue, screenshots, PDFs, running scripts on a page, and the
  server's own extraction with a model.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the guide and the server code
above, with made-up data.

```sh
openduct app check apps/crawl4ai --bar 80
openduct app test apps/crawl4ai
```
