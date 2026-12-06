# Gumroad

A creator's [Gumroad](https://gumroad.com) store: sales with what was paid and Gumroad's fee, the products, and a run
for each sale (or refund) as Gumroad pings it.

## Source

Written by hand from Gumroad's API documentation (<https://gumroad.com/api>, read 2026-12-04, whose source is in
`app/javascript/components/ApiDocumentation` of github.com/antiwork/gumroad) and its Ping page
(<https://gumroad.com/ping>): the form fields of a ping and its `X-Gumroad-Signature`. Labels and descriptions are
our own words.

## Signing in

**An access token**: in Gumroad, **Settings** → **Advanced** → **Applications**, create an application, then press
**Generate access token**. It is sent as the `access_token` parameter. The API docs do not give the addresses of
Gumroad's OAuth sign-in, so it is not offered. For the trigger, add the **ping signing secret** (below).

## Actions

- **List sales** (`list_sales`): successful sales after or before a date, of one product, to one buyer or with one
  order number, every page (up to 2,000). `price`, `gumroad_fee`, `tax_cents` and `shipping_cents` are in cents.
- **Get a sale** (`get_sale`): one sale by id, with the payment processor's fee (`processor_fee_cents`) and tip.
- **List products** (`list_products`): name, price in cents, currency, address, published or not, and sales so far.

## Triggers

- **A sale or refund** (`sale`): each ping Gumroad sends - the form fields as Gumroad sends them, all text: `sale_id`,
  `product_id`, `product_name`, `email`, `full_name`, `price` and `gumroad_fee` (US cents, whatever the product's
  currency), `quantity`, `test`, `resource_name` (`sale` or `refund`) and the rest Gumroad lists. Refunds run only
  when `refunds` is on. A ping sent twice runs once (by `sale_id` and `resource_name`). To set it up: **Settings** →
  **Advanced** → **Ping**, give the workflow's address as the Ping URL, **turn signing on**, and copy the signing
  secret into the credential. An unsigned ping, or one with a wrong signature, is refused. **Send test ping** sends
  the latest sale with `test` set to `true`.

## Not done

- Refunding, marking as shipped, revoking access, licences, subscribers, offer codes and product changes.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - sales over two pages, a sale read
back, the products, a sale not found, a signed sale ping, a refund not asked for, and an unsigned ping.

```sh
openduct app check apps/gumroad --bar 80
openduct app test apps/gumroad
```
