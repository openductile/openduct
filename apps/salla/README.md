# Salla

A store on [Salla](https://salla.com): its orders listed and looked up, an order's status changed, and its
products, customers and order statuses read.

## Source

Written by hand from Salla's Merchant API documentation, read on 2026-12-19, each API page with its API
description: Authorization (<https://docs.salla.dev/authorization>), Pagination
(<https://docs.salla.dev/pagination>), Responses (<https://docs.salla.dev/responses>), List Orders
(<https://docs.salla.dev/orders/list>), Orders Details (<https://docs.salla.dev/orders/details>), Update Order
Status (<https://docs.salla.dev/order-status/update-order-status>), List Order Statuses
(<https://docs.salla.dev/order-status/list-order-statuses>), List Products
(<https://docs.salla.dev/product/list-product>), Product Details
(<https://docs.salla.dev/product/product-details>), List Customers (<https://docs.salla.dev/5394121e0>), Customer
Details (<https://docs.salla.dev/customer/details>) and Store Information
(<https://docs.salla.dev/merchants/store-info>). Labels and descriptions are our own words.

## Signing in

The merchant signs in at Salla (OAuth 2.0), through an app of your own:

1. In the Salla Partners Portal (<https://salla.partners>), make an app, choose the custom OAuth mode, and give it
   the callback address the credential's form shows.
2. Give the app the scopes its actions need: `orders.read` (and write access to orders, to change a status), read
   access to products and customers, and `offline_access`, so the token can be renewed.
3. In the credential, type in the app's **Client ID** and **Client secret**, then **Connect**, and sign in as the
   store's merchant.

The token is sent as `Authorization: Bearer ...` and renewed with its refresh token as it runs out.

## Actions

- **The store** (`get_store`): what Check asks.
- **List orders** (`list_orders`): by `from_date` and `to_date`, `customer_id`, `reference_id`, `coupon`, `unread`.
- **Look up an order** (`get_order`): with `light`, without shipments, items, the pick-up branch and customer
  groups.
- **Change an order's status** (`update_order_status`): `status` is the new status's slug, or `status_id` its id.
- **List order statuses** (`list_order_statuses`).
- **List products** (`list_products`), **Look up a product** (`get_product`).
- **List customers** (`list_customers`), **Look up a customer** (`get_customer`).

## Limits

- **Orders are read page after page**, 30 each (Salla's most for orders), up to 600; Salla asks that pages be
  taken in order and within 15 minutes, and answers an out-of-order page with nothing. Narrow a long list with
  dates. Products and customers read 60 a page.
- **Orders are no longer listed by a status's name.** Salla's `status` filter takes a list of status ids, and its
  documentation does not say how a list is written in the address, so the app does not send it (nor the other
  list filters: payment method, branch, tags, source). Filter by `status.slug` in the workflow.
- Salla's documentation marks `format=light` as required on an order's details while describing it as a way to
  leave parts out; the app sends it only when `light` is on.
- Its token examples name the token's life `expires` in one place and `expires_in` in another. Where Salla gives
  no `expires_in`, the token is renewed when Salla stops taking it.
- Making and changing orders, products and customers, shipments, coupons, abandoned carts and webhooks are not
  done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (orders over two pages), a status change refused before it is sent,
and a refusal (401, the documentation's own example), with a made-up store, customer and products. The store, the
order list and the refusal are shaped as the documentation's examples; statuses, products, customers and an
order's details are shaped from the documentation's field lists, with example values. The sign-in at Salla is not
recorded: recordings start from a token.

```sh
openduct app check apps/salla --bar 80
openduct app test apps/salla
```
