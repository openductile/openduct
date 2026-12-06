# BookStack

Your own [BookStack](https://www.bookstackapp.com) wiki: pages found, read as Markdown or text, added and changed,
books listed, a search across everything, and a run each time a page is added or changed.

## Source

Written by hand from BookStack's API documentation, the page each BookStack serves at `/api/docs` (read on
<https://demo.bookstackapp.com/api/docs>, 2026-12-04): authentication, listing parameters (`count`, `offset`, `sort`,
`filter[field:op]`), pages, books, search and the error shape. The webhook's events and content are from BookStack's
own code (`format-example.blade.php` and `ActivityType.php` on codeberg.org/bookstack/bookstack). Labels and
descriptions are our own words.

## Signing in

- **Address**: your BookStack's, such as `https://wiki.example.com`.
- **API token**: in BookStack, your profile → **Edit Profile** → **API Tokens** → **Create Token** (your role needs
  the *Access System API* permission). Both its ID and secret are needed; the token acts with your permissions.
- **Webhook token** (only for the trigger): any long random text of your choice; it goes after the webhook's address.

## Actions

- **List pages** (`list_pages`): of one book or chapter, changed after a date, or with a name like the words given,
  newest change first; up to 1,000.
- **Get a page** (`get_page`): with its `html`, its `markdown` (when written in Markdown), tags and comments.
- **Read a page as Markdown or text** (`export_page`): the whole page as `markdown`, `plaintext` or `html`.
- **Add a page** (`create_page`): in a book or chapter, in Markdown or HTML, with tags.
- **Change a page** (`update_page`): its name, content, tags (they replace the old ones), with a revision note;
  given a book or chapter, it moves there.
- **List books** (`list_books`): for the book id a page goes in.
- **Search** (`search`): as BookStack's search box, with `{type:page}`, `[tag=value]` and the like.

## Triggers

- **A page added or changed** (`page_changed`): each event BookStack's webhook sends, by default only
  `page_create` and `page_update` (others, such as `page_move`, `page_delete` or `chapter_create`, when named):
  `event`, `text` (such as *Bo updated page "Closing the shop"*), `triggered_by`, `url`, and `related_item` (the
  page, with `current_revision.changelog`). In BookStack, **Settings** → **Webhooks** → **Create Webhook**: give
  this trigger's address followed by `?token=` and the credential's webhook token, and pick the events. BookStack
  does not sign its webhooks, so a delivery without the right token runs nothing.

## Not done

- Chapters, shelves, attachments, images, users, roles and the recycle bin.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up pages - a book's changed pages, one page
read and read as Markdown, one added and changed, books, a search, a page not found, a page change with the token, one
without, and an event not asked for.

```sh
openduct app check apps/bookstack --bar 80
openduct app test apps/bookstack
```
