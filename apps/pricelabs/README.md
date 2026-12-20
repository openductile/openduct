# PriceLabs

Short-term rental pricing with [PriceLabs](https://pricelabs.co): the account's listings with their minimum,
base and maximum price, the price recommended for each night, and a listing's prices changed.

## Source

Written by hand from the PriceLabs Customer API reference, read on 2026-12-19: Enable the API
(<https://developers.pricelabs.co/customer-api/api-reference/enable-the-api>), Get all listings in an account
(<https://developers.pricelabs.co/customer-api/api-reference/customer-api/listings/all-listings>), Update one or
more listings in an account
(<https://developers.pricelabs.co/customer-api/api-reference/customer-api/listings/update-listings>) and Get prices
for listings (<https://developers.pricelabs.co/customer-api/api-reference/customer-api/prices/for-listings>).
Labels and descriptions are our own words.

## Signing in

In PriceLabs, **Account Settings**, **API Details**, **Enable** (PriceLabs says additional charges apply), then
**Copy API Key**. It is sent in the `X-API-Key` header. A team member's key reaches only the listings that member
may see.

## Actions

- **List listings** (`list_listings`): every listing across the connected booking systems, with `id`, `pms`, `min`,
  `base`, `max`, `currency`, `push_enabled`. What Check asks.
- **Read a listing's prices** (`list_prices`): one record a night - `price` (recommended), `user_price` (last seen
  at the booking system; -1 when the night is unavailable), `min_stay`, `demand_desc`. `listing_id` and `pms` are
  the listing's, as List listings gives them.
- **Change a listing's prices** (`update_listing`): `min`, `base`, `max`, and `push_enabled` (true or false, sent
  as the text PriceLabs asks for). Only what is given changes.

## Limits

- PriceLabs allows 60 requests a minute for a key, and refreshes prices every 24 hours.
- One listing for each step: the API takes several in one request, the actions send one.
- A listing PriceLabs has no prices for is answered with an error in place of prices; the step fails with it.
- Tags and groups, date-specific overrides, refreshing and syncing a listing, rate plans, neighbourhood data and
  the reasons behind a price are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action, a listing answered with an error (200), and a refusal (400,
`{error, desc}`), with made-up listings shaped as the reference's examples. The two refusals' words are examples.

```sh
openduct app check apps/pricelabs --bar 80
openduct app test apps/pricelabs
```
