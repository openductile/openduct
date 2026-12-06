# Lightspeed Retail (X-Series)

Stock in [Lightspeed Retail (X-Series)](https://www.lightspeedhq.com/pos/retail/): inventory levels against reorder
points by outlet and supplier, products, suppliers with their contact details, and items as they drop under their
reorder point.

## Source

Written by hand from Lightspeed's X-Series API pages, read on 2026-12-04: <https://x-series-api.lightspeedhq.com/docs/authorization>
(personal tokens, the store's domain prefix), the 2026-10 API reference listed in
<https://x-series-api.lightspeedhq.com/llms.txt> (`POST /inventory_levels`, `GET /products`, `GET /products/{id}`,
`GET /suppliers/{supplier_id}`), <https://x-series-api.lightspeedhq.com/docs/pagination> and
<https://x-series-api.lightspeedhq.com/docs/webhooks>. Labels and descriptions are our own words.

## Signing in

**A personal token**: an admin user makes one in Lightspeed Retail (X-Series), as Lightspeed's help page *Retail POS
(X-Series) Personal Tokens* describes. Lightspeed offers personal tokens to retailers on the **Plus** plan. Give the
store's domain prefix too: `cornershop` for `cornershop.retail.lightspeed.app`.

Lightspeed's OAuth sign-in asks for each store's token at an address of the store's own
(`https://<domain prefix>.retail.lightspeed.app/api/1.0/token`), known only after the person signs in; OpenDuct's
OAuth sign-in takes one token address for all, so it is not offered here.

## Actions

- **List inventory levels** (`list_inventory_levels`): by product and outlet - on hand (`current_inventory_level`),
  the reorder point (`reorder_threshold`), amount and target, the supplier (`supplier_id`) and what is still to buy for
  orders; for some outlets or suppliers.
- **List products** (`list_products`) and **Get a product** (`get_product`): id, SKU, variant name, whether active,
  prices and suppliers (the 2026-10 product model).
- **Get a supplier** (`get_supplier`): its name and `contact` - company, contact person, `email`, phones and address.

## Triggers

- **An item drops under its reorder point** (`below_reorder_point`): every 15 minutes the inventory levels with a
  reorder point are read; a product at an outlet whose stock went under its reorder point - or back over it - starts a
  run with `name`, `on_hand`, `reorder_point`, `reorder_amount`, `supplier_id` and `below` (true when under). The first
  poll notes where each one stands. Lightspeed's own webhooks are signed only for OAuth apps, and Lightspeed advises
  polling to stay in step, so the trigger asks.

## Not done

- Sales, customers, registers, purchase orders and stock orders, product changes, the OAuth sign-in and webhooks, and
  Lightspeed's other point-of-sale products (R-Series, Restaurant).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up stock - an outlet's levels, products over
two pages, one product, a supplier with its email, a refusal, and an item found under its reorder point.

```sh
openduct app check apps/lightspeed_retail --bar 80
openduct app test apps/lightspeed_retail
```
