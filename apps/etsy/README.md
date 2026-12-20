# Etsy

An Etsy shop: its listings read and drafted, its orders listed and looked up with what was bought and where it goes,
and tracking added to an order.

## Source

Written by hand from Etsy's API description (OpenAPI, "Etsy Open API v3" 3.0.0,
https://www.etsy.com/openapi/generated/oas/3.0.0.json) and its guides Authentication and Webhooks
(https://developers.etsy.com/documentation/essentials/authentication and `/essentials/webhooks`), read 2026-12-19.
Labels and descriptions are our own words.

## Signing in

A person signs in at Etsy (OAuth 2.0, with PKCE), through an app of their own at Etsy:

1. At https://www.etsy.com/developers/your-apps make an app. It has a **keystring** and a **shared secret**. Give it,
   as its callback address, the one the credential's form shows.
2. Add an Etsy credential: the keystring as the **Client ID**, the shared secret as the **Client secret**, then
   **Connect**. The scopes asked are `shops_r`, `listings_r`, `listings_w`, `transactions_r` and `transactions_w`.

Every call carries the token and, as Etsy requires, an `x-api-key` header of `keystring:shared_secret`. A token lasts
an hour and is renewed with its refresh token, which lasts 90 days: a credential unused for longer signs in again.

## Actions

- **Look up who is signed in** (`get_me`): the member's id and their shop's id, which the other actions ask for.
- **Look up a shop** (`get_shop`).
- **List a shop's listings** (`list_shop_listings`): of one state (`active` when empty), every page of 100, up to
  1,000.
- **Look up a listing** (`get_listing`).
- **Draft a listing** (`create_listing`): a physical product's draft, sent as a form as Etsy takes it. A price is in
  the shop's currency; a listing needs an image and a shipping profile before it can go live.
- **List a shop's orders** (`list_orders`): Etsy's receipts, newest first, every page of 100, up to 1,000; only paid
  or unpaid (`was_paid`), shipped or not (`was_shipped`), or made in a time span. Each says `is_paid` and
  `is_shipped`, and holds its lines in `transactions`.
- **Look up an order** (`get_order`): one receipt by its id.
- **Add tracking to an order** (`add_shipment_tracking`): Etsy emails the buyer each time, and gives the order back.

Amounts are records of `amount`, `divisor` and `currency_code`: 3350 with a divisor of 100 is 33.50.

## Limits

- **Webhooks** (`order.paid`, `order.shipped`, `listing.updated`, ...) are set up in the app's Webhook portal at
  Etsy; this app has no trigger for them. A delivery holds only `event_type`, `resource_url` and `shop_id` (and
  `listing_id`, `product_id` for listings and inventory): read the order itself with **Look up an order**, the
  receipt's id being the last part of `resource_url`.
- A buyer's address fields, and adding tracking, are kept in some regions to applications Etsy has approved as
  partners (others are refused with 403), a personal-use app owned by the seller excepted.
- Inventory, images, shipping profiles, reviews and payments are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action and a refusal, with made-up data shaped as the description's schemas.
Not checked against Etsy: that its token address takes the client secret the sign-in sends beside the client id
(the guide lists the client id alone).

```sh
openduct app check apps/etsy --bar 80
openduct app test apps/etsy
```
