# Notion

Pages of a [Notion](https://www.notion.so) database: read and added.

## Signing in

In Notion, **Settings → Connections → Develop or manage integrations → New integration** (internal). Copy its secret
into a Notion credential, then open each database it should reach and **⋯ → Connections → add** the integration.

## Actions

- **Find pages and databases** (`search`): by words in the title, with each one's id; every page.
- **Read a database's pages** (`query_database`): optionally those a filter holds for; every page.
- **Add a page to a database** (`add_page`): its properties in Notion's own form, and what it says (`content`: up to
  100 of Notion's blocks; content added 2026-12-03, recorded exchanges only).
- **Read a page's properties** (`get_page`): by its id, as they are now - a property of more than 25 items (text
  pieces, people, relations) gives its first 25. Tested with recorded exchanges only (added 2026-12-04).
- **Read a page's text** (`read_page_text`): what a page says, block by block - paragraphs, headings, list items,
  to-dos, quotes, callouts, toggles and code - each with its type and its text without styling; what sits inside a
  block (a toggle's contents, sub-items) is not read. From Notion's
  [Retrieve block children](https://developers.notion.com/reference/get-block-children), read 2026-12-04; the
  integration needs the read content capability. Tested with recorded exchanges only (added 2026-12-04).
- **Change a page's properties** (`update_page`): only those given; `archived: true` moves it to Notion's trash,
  where it can be restored. Tested with recorded exchanges only (added 2026-12-03).

## Triggers

- **A new item in a database** (`new_item`) and **An item changed in a database** (`updated_item`), asked every 5
  minutes: the database must be shared with the integration.

## API version

Notion-Version **2022-06-28**, kept on 2026-12-16 although Notion's newest is 2026-12-01. Notion still serves it, for
a database with a single data source: a database given a second data source in Notion makes *Read a database's
pages*, *Add a page to a database* and both triggers fail on it. From 2025-09-03 on, a database is read through its
data source - another id, which a request finds from the database's (`GET /v1/databases/{id}`) - and the action and
the triggers would ask for that first; an action that reads every page, and a trigger, are one request each here.
2026-03-11 also says `in_trash` for `archived`, and 2026-12-01 gives only each page's title from a query unless each
property is named. Read in Notion's upgrade guides and changelog on 2026-12-16.

## Tested

Run against a live test account on 2026-11-16 (a Notion workspace): Find pages and databases worked. The two database
actions and the triggers are tested against recorded exchanges only.

Recorded exchanges from Notion's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
