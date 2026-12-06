# Brandfetch

A company's brand from [Brandfetch](https://brandfetch.com): its logos, colors, fonts and company details by domain,
ticker or ISIN, a written summary of what it does, a search by name, and the merchant behind a card transaction -
for a new customer's logo and colors in a record, on-brand documents, or cleaner bank statements.

Written by hand, in our own words, from the API descriptions Brandfetch's reference pages carry (OpenAPI 3.0.1 on
each page; read 2026-11-28, Brandfetch's pages, no open licence named, nothing copied): the
[Brand API](https://docs.brandfetch.com/reference/brand-api) and its routes by
[domain](https://docs.brandfetch.com/reference/brand-api-domain),
[ticker](https://docs.brandfetch.com/reference/brand-api-ticker) and
[ISIN](https://docs.brandfetch.com/reference/brand-api-isin), its
[batch](https://docs.brandfetch.com/reference/brand-api-batch), the
[Brand Context API](https://docs.brandfetch.com/reference/brand-context-api), the
[Brand Search API](https://docs.brandfetch.com/reference/brand-search-api), the
[Transaction API](https://docs.brandfetch.com/reference/transaction-api), the
[viewer](https://docs.brandfetch.com/reference/viewer-api) and
[authentication](https://docs.brandfetch.com/concepts/authentication). We found no one description of the whole API
to download.

## Signing in

Brandfetch has two credentials, both in its [developer dashboard](https://developers.brandfetch.com):

- **An API key** (`brandfetch`): the secret key, sent as a bearer token - for every action but the search by name.
- **A client ID** (`brandfetch_client`): the public ID, sent in the address (`c=`) - for **Search brands by name**
  only, which takes nothing else.

## Actions

- **Get a brand** (`get_brand`, the default): from a domain, a website or email address on it, a ticker, an ISIN, a
  crypto symbol or a brand id - `name`, `description`, `logos` (each with its files), `colors`, `fonts`, `images`,
  `links` and `company` (size, founding year, industries, place); the full `palette` and type styles if asked.
- **Get a brand by its domain** (`get_brand_by_domain`), **by its stock ticker** (`get_brand_by_ticker`) and **by
  its ISIN** (`get_brand_by_isin`): the same, when the kind is known - `bhp.ax` as a ticker, not a domain.
- **Get many brands at once** (`get_brands`): up to 100; each result has its `status` (200 with the `brand`, 202
  queued, 404 none ...).
- **Get what a company does** (`get_brand_context`): `identity`, `positioning`, `brand` (voice and style) and
  `competition`, as data for an AI step.
- **Search brands by name** (`search_brands`): with a client ID credential. Brandfetch asks that these results are
  not stored: keep only the domain picked.
- **Identify a transaction's merchant** (`identify_transaction`): from the statement's text and the country.
- **Check the API key** (`check_key`): its name, organization and credits used.

None changes anything, so a preview runs it for real; each brand found uses one of the key's credits. A brand
Brandfetch does not hold yet is read from the company's site first, which can take a while. Brandfetch lets brand
data be kept for up to 30 days, and asks that logo images from its CDN are linked to, not copied.

## Not done

- The Logo API (an image address for a page, not data), the brand by crypto symbol's own route, checking whether a
  brand is held (HEAD), the summary as Markdown, GraphQL, and paying for a single request without an account.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference with a made-up company (`tests/`): every action, the search with a client
ID credential, and three refusals in the words the reference gives - no brand (404), a quota used up (429) and an
unknown key (403).

```sh
openduct app check apps/brandfetch --bar 80
openduct app test apps/brandfetch
```
