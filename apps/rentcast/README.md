# RentCast

US property data from [RentCast](https://www.rentcast.io): public property records, value and rent estimates with the
comparables behind them, homes listed for sale or rent, and zip code market statistics.

## Source

Written by hand from RentCast's API documentation, <https://developers.rentcast.io>, read on 2026-12-04: Getting
Started, Pagination, Response Codes, Search Queries, Property Types, and the references and schemas for property
records, value and rent estimates, sale and rental listings, and market statistics. Labels and descriptions are our
own words.

## Signing in

- **An API key** (`rentcast`): made in RentCast's API dashboard (<https://app.rentcast.io/app/api>), sent in the
  `X-Api-Key` header. RentCast's API is a subscription of its own, billed by the number of requests; its free plan
  allows a small number a month. A key may be limited in the dashboard (by IP address, for one).

## Actions

- **Find property records** (`find_properties`): by full address (`Street, City, State, Zip`), or in a city, state or
  zip code; bedrooms, size, year built, last sale, owner, tax assessments; up to 2,000 (500 a request).
- **Estimate a home's value** (`value_estimate`) and **Estimate a home's rent** (`rent_estimate`): by full address,
  with a low-high range and the comparable listings behind it (5 to 25, 15 by default); bedrooms, bathrooms and size
  given bring closer comparables.
- **Find listings** (`find_listings`): homes for sale, or for long-term rent (`kind: rental`), by address and radius
  or in a city, state or zip code; by status, price, bedrooms (a value or a range such as `3:5`) and days on the
  market; up to 2,000.
- **Market statistics for a zip code** (`market_statistics`): sale and rental prices and rents, price per square
  foot, days on the market, new and total listings, and month by month history (keyed `YYYY-MM`).

RentCast answers 404 when a search finds nothing, which fails the step: a workflow where nothing found is normal goes
on after it (`on_error: continue`).

## Not done

Random property records, records and listings by id, short-term rental estimates.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, both kinds of listing and a refusal, with made-up
data.
