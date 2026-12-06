# Confluence

Pages and spaces of a [Confluence](https://www.atlassian.com/software/confluence) Cloud site: found with a CQL
search, read with their text, and added.

## Source

Written by hand from Atlassian's REST API references, read 2026-12-04: the v2 API for pages and spaces
(<https://dac-static.atlassian.com/cloud/confluence/openapi-v2.v3.json>, shown at
<https://developer.atlassian.com/cloud/confluence/rest/v2/intro/>) and the v1 API for CQL search
(<https://dac-static.atlassian.com/cloud/confluence/swagger.v3.json>, `GET /wiki/rest/api/search`), as v2 has no
search. The labels and descriptions are our own words.

## Signing in

**An email and an API token** (`confluence`): make an API token at <https://id.atlassian.com/manage-profile/security/api-tokens>
and give it with the email you sign in to Atlassian with and the site's name (`mycompany` of
`mycompany.atlassian.net`). Confluence answers with what that person may see and do, no more.

## Actions

- **Find pages** (`search`, the default): a CQL search - `space = OPS AND type = page AND text ~ "disk full"` - with
  each page's id, title, a short excerpt, its whole link, its space and when it last changed; the best first, up to
  50 (one page of answers). Put words that come from people inside the quotes of `text ~ "..."` with their own quotes
  taken out.
- **Read a page** (`get_page`): its text in storage format (Confluence's HTML), its title, space, parent, its
  version (number, date, message) and its links (`_links.base` + `_links.webui` is its address).
- **Add a page** (`create_page`): published in a space, under a parent page (the space's home page when none is
  given), its text as storage-format HTML.
- **Find spaces** (`list_spaces`): with their ids, which Add a page needs - all of them (up to 250), or those with the
  keys given.

## Not done

- Pages past the first of a search's answers, and of a site's spaces past the first 250 (Confluence gives the next
  page as an address with a cursor, relative to the site).
- Changing and removing pages, attachments, comments, labels, blog posts, and Confluence's webhooks.
- Signing in with OAuth 2.0 (3LO).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the API descriptions above,
with made-up data.

```sh
openduct app check apps/confluence --bar 80
openduct app test apps/confluence
```
