# YOURLS

Short links from your own [YOURLS](https://yourls.org) site - made, looked up, and counted.

Written by hand from YOURLS's API documentation, <https://yourls.org/docs/guide/advanced/api> and
<https://yourls.org/docs/guide/advanced/passwordless-api> (CC BY 4.0, fetched 2026-11-28). The documentation shows
one answer only, so what each action answers is taken from YOURLS's source:
<https://github.com/YOURLS/YOURLS> at commit `e903db7b904e` (MIT) - `yourls-api.php`,
`includes/functions-api.php`, `includes/functions-shorturls.php`. Labels and descriptions are our own words.

## Signing in

YOURLS is self-hosted: every credential holds the site's address (`https://sho.example.com`), and requests go to
`<address>/yourls-api.php`.

- **A signature token** (`yourls`): the secret signature token on the **Tools** page of the YOURLS admin. It is
  sent as the `signature` parameter - no password leaves the workflow.
- **A user name and password** (`yourls_password`): a YOURLS user's, sent as `username` and `password`.

## Actions

- **Shorten a link** (`shorten`, the default): with a keyword of your choice or the next in line, and a title.
- **Look up where a short link goes** (`expand`).
- **Look up a short link's clicks** (`get_link_stats`).
- **List links** (`list_links`): the most followed, the least, the newest or some at random - under `links` as
  `link_1`, `link_2`, ..., as YOURLS answers them, with the site's totals under `stats`.
- **Look up the totals** (`get_totals`), **Look up the version** (`get_version`).

A long address the site has shortened before is refused by YOURLS (409) with a message that names the short link
it already has - unless the site allows duplicates (`YOURLS_UNIQUE_URLS` set to false).

## Not done

- The time-limited signature (a hash of a timestamp and the token): the plain token is sent instead.
- Actions that plugins add (deleting or changing a link is not in YOURLS itself).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the documentation's example and the source's answers (`tests/`), with a made-up site and
token. The refusal is YOURLS's own ("Error: short URL not found").

```sh
openduct app check apps/yourls
openduct app test apps/yourls
```
