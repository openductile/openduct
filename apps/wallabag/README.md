# wallabag

Your [wallabag](https://wallabag.org) read-it-later: an article saved by its address with tags, the saved ones listed
with their text - unread, archived or starred, of a tag, or changed since a time - and an article archived, starred,
retitled or tagged.

## Source

Written by hand from wallabag's developer documentation (<https://doc.wallabag.org/developer/api/oauth/> and
<https://doc.wallabag.org/developer/api/methods/>, read on 2026-12-04) and the parameters its API reference
(`/api/doc` on every wallabag) is made from, in `src/Controller/Api/EntryRestController.php` of
`github.com/wallabag/wallabag`. Labels and descriptions are our own words.

## Signing in

wallabag's API takes an hour's token, given for an API client's id and secret with your user name and password
(the password grant; an API client is not allowed client credentials). Create a client under **API clients
management → Create a new client**, and give its ID and secret, your user name and password, and your wallabag's
address (`https://app.wallabag.it` for the hosted one). Each action asks for a token first, then makes its call.

## Actions

- **List saved articles** (`list_entries`): newest first unless said; unread or archived, starred, with all of some
  tags, or changed since a time (seconds since 1970); 30 unless said, one page. Each: `id`, `title`, `url`,
  `domain_name`, `reading_time` (minutes), `is_archived`, `is_starred` (1 or 0), `tags`, `created_at`, `updated_at`,
  and `content` (HTML) unless asked without.
- **A saved article** (`get_entry`): one by its id, with its text.
- **Save an article** (`save_url`): an address, with a title and tags (separated by commas), archived or starred if
  said; wallabag fetches the page. An address saved already gives the article it has.
- **Archive, star or tag an article** (`update_entry`).

## Not done

A trigger (wallabag sends no webhooks, and a list read after signing in cannot be polled: a workflow on a schedule
lists the articles changed since its last run instead), more than one page, removing articles or tags, annotations,
exports, tagging rules, users and the refresh token.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - the unread articles since a time,
one article, an article saved with a tag, an address that is not one and a wrong password (both refused), and an article
archived and tagged.

```sh
openduct app check apps/wallabag --bar 80
openduct app test apps/wallabag
```
