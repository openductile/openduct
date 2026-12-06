# Docmost

Your own [Docmost](https://docmost.com) wiki: spaces, the pages changed most recently, one page read as Markdown, a
full-text search, pages added, and a run for each page added or changed.

## Source

Written by hand from Docmost's API reference, <https://docmost.com/api-docs> (the OpenAPI description it shows,
version 1.1.0), read on 2026-12-04: API keys, the `{data, success, status}` answers, cursor paging, spaces, recent
pages, page info, page create, search and the error shape. That the recent pages come newest change first is from
Docmost's code (`page.repo.ts`). Labels and descriptions are our own words.

## Signing in

- **Address**: your Docmost's, such as `https://docs.example.com`.
- **API key**: in Docmost, **Settings** → **API keys** → create one. API keys come with Docmost's paid editions
  (the cloud Business plan, or an Enterprise licence on your own server: see docmost.com/pricing); a workspace whose
  licence does not include them is refused with *Forbidden resource*. The key acts as the user who made it, in the
  spaces they belong to.

## Actions

- **List spaces** (`list_spaces`): for the space id the other actions ask for.
- **List recently changed pages** (`list_recent_pages`): of one space or every space you belong to, the newest
  change first - id, title, space, `createdAt`, `updatedAt` (not the content); up to 500.
- **Get a page** (`get_page`): with its `content` as Markdown (or HTML), its space, who made and last changed it.
- **Search pages** (`search`): full-text, best first, with a highlighted extract.
- **Add a page** (`create_page`): in a space, at its top or under another page, its content written in Markdown.

## Triggers

- **A page added or changed** (`page_changed`): each page added or changed in one space (or every space of yours),
  asked for every 15 minutes. Docmost sends no webhooks, so this asks for the recently changed pages and starts a
  run for each one new or changed since the last poll. The first poll only notes what is there.

## Not done

- Moving, deleting and restoring pages, comments, shares, groups, bases, templates, exports and imports.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up pages - the spaces, a space's recent
pages, one page as Markdown, a search, a page added, a page not found, a workspace whose licence lacks the API, and a
changed page found by the trigger.

```sh
openduct app check apps/docmost --bar 80
openduct app test apps/docmost
```
