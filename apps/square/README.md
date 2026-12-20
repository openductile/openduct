# Square

Customers and payments in [Square](https://squareup.com).

## Signing in

In the Square Developer Console, open your application and copy its **Production access token** (or the Sandbox one,
to test) into a Square credential.

## Actions

- **Add a customer** (`create_customer`).
- **List payments** (`list_payments`), from a time on, before a time, at one location: every page (100 a page).
- **Find orders** (`search_orders`): the orders of up to ten locations, made between two times, in the states chosen
  (`OPEN`, `COMPLETED`, `CANCELED`, `DRAFT`), the newest first, every page. The token needs `ORDERS_READ`.
- **Look up an order** (`get_order`): by its id.
- **List locations** (`list_locations`): each with its id, name, time zone and currency. Tested with a recorded
  exchange only (added 2026-12-03).
- **List the catalog's items** (`list_catalog`): what you sell, each item with its variations, their ids and prices;
  categories, modifiers or taxes when asked for. Every page.
- **Create a payment link for a pickup order** (`create_payment_link`): catalog items by their variation's id,
  priced by Square, for someone to collect; the buyer pays at the link, and the paid order shows in your Square orders.
  The same key never makes a second one. Both tested with recorded exchanges only (added 2026-12-04).

## Triggers

- **A payment made (or changed)** (`payment`): each payment of the kinds chosen (`payment.created`,
  `payment.updated`), signed with the subscription's key over the workflow's address and the delivery. Turning the
  workflow on subscribes the address and keeps the key Square gives; turning it off deletes the subscription. Reach
  the studio at the address Square was given: a delivery signed for another address is refused.

## API version

Square-Version **2026-11-18**, the newest on 2026-12-16
([Square's release notes](https://developer.squareup.com/docs/changelog/connect)); it was 2025-01-23. Square keeps old versions and retires single endpoints and fields instead, each announced at
least 12 months ahead. Between the two, none of the requests or answers the actions use changed. Two things work
differently: a payment link may now be paid by bank transfer (ACH) for eligible US sellers, a payment that stays
pending for days - fulfil on a payment that is `COMPLETED`; and webhooks are retried 11 times over 24 hours (was 19
over 48). *List payments* without a location lists the seller's main location's, as it always did (it said "all").
Checked against Square's reference pages and recorded exchanges only, not a live account, on 2026-12-16.

## Tested

Run against a live test account on 2026-11-16 (Square's sandbox): List payments and Add a customer worked. The actions
added since, and the triggers, are tested against recorded exchanges only.

Recorded exchanges from Square's documented requests and answers (`tests/`).

Find orders and Look up an order were added on 2026-11-28 from Square's API description
(<https://github.com/square/connect-api-specification/blob/master/api.json>, Apache 2.0, read that day; the reference:
<https://developer.squareup.com/reference/square/orders-api/search-orders>) with recorded exchanges only.

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
