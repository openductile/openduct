# SimplyRETS

MLS listings and open houses through [SimplyRETS](https://simplyrets.com), which brings an MLS's RETS or Web API feed
to agents and brokers as one simple API: searched, read one by one, and each new listing as it comes on the market.

## Source

Written by hand from SimplyRETS's API description, <https://docs.simplyrets.com/api/simplyrets-openapi.yaml> (shown
at <https://docs.simplyrets.com/api/index.html>), read on 2026-12-04: HTTP basic sign-in, the listings search and its
parameters, single listings, open houses, paging by the `Link` header, and refusals. Labels and descriptions are our
own words.

## Signing in

- **An app's API key and secret** (`simplyrets`), sent as HTTP basic. A SimplyRETS app is set up for an agent's or a
  brokerage's MLS feed, which the MLS must approve; the key and secret are on the app in the SimplyRETS account. The
  demonstration feed takes the key `simplyrets` and the secret `simplyrets`. An app with several MLS feeds names the
  one to read as `vendor` on each action.

## Actions

- **Find listings** (`find_listings`): by words (an MLS number, a street, a city, a zip code), status, type, price,
  bedrooms, bathrooms, size, city, zip code, listing agent or brokerage, listed or changed since a date; newest
  listed first unless another order is asked for; up to 2,500 (500 a request).
- **Look up a listing** (`get_listing`): by its SimplyRETS id (`mlsId`, not the MLS number): price, address, rooms,
  features, remarks, photos, school, tax, agent and office.
- **Find open houses** (`find_open_houses`): of a listing, an agent or a brokerage, in a city, from a date, with the
  listing each is for; up to 2,500.

What a listing holds depends on what the MLS sends: fields it does not provide are empty.

## Triggers

- **A new listing** (`new_listing`): each listing that comes on the market, newest listed first, asked for every 15
  minutes; of an agent, a brokerage, a city or a type when named. (SimplyRETS refreshes its feeds from the MLS every
  so often, so a listing may come a while after the MLS has it.)

## Not done

Agents, offices, closed sales analytics, and the `include` fields some MLSs offer.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, a refusal, two pages of listings and a poll of new
listings, with made-up data.
