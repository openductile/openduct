# Google Search Console

How a site does in Google Search, from [Search Console](https://search.google.com/search-console): clicks, views,
click rate and average position by search, page, country, device or day; the account's sites and their sitemaps; and
whether a page is indexed, and why not.

## Source

Written by hand from Google's [Search Console API reference](https://developers.google.com/webmaster-tools/v1/api_reference_index)
(the pages for `searchanalytics.query`, `sites`, `sitemaps` and `urlInspection.index.inspect`) and its discovery
document (`https://searchconsole.googleapis.com/$discovery/rest?version=v1`, revision 20261202), read on 2026-12-04.
Labels and descriptions are our own words.

## Signing in

**Sign in with Google (Search Console, read only)** (`google_search_console`), as a person who may see the site in
Search Console. Scope: `https://www.googleapis.com/auth/webmasters.readonly` - it reads, and changes nothing.

### Registering this installation with Google (once, by its admin)

1. In the [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and turn on the
   **Google Search Console API**.
2. **APIs & Services → OAuth consent screen**: set it up (Internal, for your own Google Workspace; External
   otherwise), with the scope above.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in OpenDuct under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret** into **Settings → App sign-ins → Google Search Console**. One OAuth
   client serves every Google app of this installation: give it each app's scope, and the same ID and secret to each.

The Search Console scope is one Google checks before an External app may use it with anyone's account; for your own
Workspace (Internal), it is used at once.

## Actions

- **Search performance** (`query_search_analytics`, the default): between two days, grouped by `query`, `page`,
  `country`, `device` or `date` (several, separated by commas), optionally only pages or searches holding some words,
  one country (`deu`) or device (`MOBILE`); up to 25,000 rows. Each row has `keys` (its groups' values, in the order
  asked for), `key` (the first), `clicks`, `impressions`, `ctr` (0 to 1) and `position` (average, 1 is top). Only final
  data is given unless `fresh: true` asks for the last days' data too, which may still change.
- **List my sites** (`list_sites`): as Search Console names them - `https://www.example.com/` (a URL prefix) or
  `sc-domain:example.com` (a whole domain).
- **List a site's sitemaps** (`list_sitemaps`): when each was given and last read, with errors and warnings.
- **Is a page indexed** (`inspect_url`): Google's `verdict` (`PASS`, `NEUTRAL`, `FAIL`), `coverage` in words, the last
  crawl, the canonical address Google chose, robots.txt, and a `link` to the inspection.

## Triggers

None: a workflow on a schedule reads what it needs (see the actions above).

## Not done

- Adding or removing sites and sitemaps (they need the full `webmasters` scope), and more than 25,000 rows at once.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - clicks by page on mobile, a domain
property with no rows, the sites, a site's sitemaps, a page not yet indexed, and a refused site.

```sh
openduct app check apps/google_search_console --bar 80
openduct app test apps/google_search_console
```
