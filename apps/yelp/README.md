# Yelp

Local businesses on [Yelp](https://www.yelp.com): businesses found by what they do and where, or by phone number,
one business's details, excerpts of its reviews, and suggestions for words being typed.

## Source

Written by hand from Yelp's Places API reference, read on 2026-12-19, each page with its OpenAPI definition: Search
(<https://docs.developer.yelp.com/reference/v3_business_search>), Phone Search
(<https://docs.developer.yelp.com/reference/v3_business_phone_search>), Business details
(<https://docs.developer.yelp.com/reference/v3_business_info>), Reviews
(<https://docs.developer.yelp.com/reference/v3_business_reviews>) and Autocomplete
(<https://docs.developer.yelp.com/reference/v3_autocomplete>). Labels and descriptions are our own words.

## Signing in

Make an app at <https://www.yelp.com/developers/v3/manage_app> and copy its **API key**. It is sent as
`Authorization: Bearer ...`.

## Actions

- **Search businesses** (`search_businesses`): `location`, or `latitude` and `longitude`; `term`, `categories`,
  `price`, `open_now` or `open_at`, `attributes`, `sort_by`. Without `limit` it reads 50 a page, up to 200.
- **Look up a business** (`get_business`): by id or alias.
- **Get a business's reviews** (`get_reviews`): up to three excerpts, in Yelp's own order.
- **Search by phone number** (`search_by_phone`): the number with `+` and the country code.
- **Suggest as someone types** (`autocomplete`).

## Limits

- Yelp's search gives up to 240 businesses for one search, and none that has no review.
- Reviews are excerpts, up to three, and Yelp's reference names one order (`yelp_sort`); the app sends no order.
  The reference says the reviews need Yelp's Enhanced or Premium plan.
- Transaction search, engagement figures and Yelp's AI chat are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (a search over two pages by offset) and a refusal (401, the
reference's own words), with made-up businesses, people and phone numbers shaped as the reference's schemas.

```sh
openduct app check apps/yelp --bar 80
openduct app test apps/yelp
```
