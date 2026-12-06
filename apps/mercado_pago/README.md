# Mercado Pago

Payment links in [Mercado Pago](https://www.mercadopago.com/) - Checkout Pro preferences, paid by card, Pix or
whatever the customer's country allows - and the payments made through them.

## Source

Written by hand from Mercado Pago's API reference, <https://www.mercadopago.com.ar/developers/en/reference>, read on
2026-12-04: Create preference (`POST https://api.mercadopago.com/checkout/preferences` with
`Authorization: Bearer <access token>`; `items` with `title`, `quantity`, `currency_id` and `unit_price`;
`external_reference` of at most 64 letters, digits, `-` and `_`; `expires` and `expiration_date_to` in
`yyyy-MM-dd'T'HH:mm:ss.SSSz`; `notification_url`, `payer`, `statement_descriptor`; `init_point` in the answer, and
its error codes such as `invalid_items`) and Get payment (`GET /v1/payments/{id}`). Labels and descriptions are our
own words.

## Signing in

**An access token**: in Mercado Pago's developer pages, **Your integrations** → your application → **Production
credentials** → the access token (`APP_USR-...`); a test account's for trying things out.

## Actions

- **Make a payment link** (`create_payment_link`): the items (title, quantity, unit price, currency), your
  reference to the order, whether and when it expires, an address told of each payment, the customer's email and the
  card statement's words. It gives the link (`init_point`) to send the customer.
- **Look up a payment** (`get_payment`): its status (`approved`, `pending`, `rejected`, `refunded` ...), amount,
  method and your reference.

## Not done

- Mercado Pago's own notifications as a trigger (their signature covers a query parameter and a request id this
  app's triggers cannot read); refunds, cancellations, searches, the Orders and Payments APIs for cards in your own
  page, subscriptions and in-person payments.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a payment link for two items that
expires, an approved Pix payment, and a refusal for an invalid price.

```sh
openduct app check apps/mercado_pago --bar 80
openduct app test apps/mercado_pago
```
