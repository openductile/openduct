# WooCommerce

Orders, customers and products of a [WooCommerce](https://woocommerce.com) store, on your own site - with their
prices and stock, read and changed.

## Signing in

In WordPress, **WooCommerce → Settings → Advanced → REST API → Add key**: Read/Write. In a WooCommerce credential,
give the store's address (`https://...`), the consumer key and the consumer secret. The store is reached over https
only; on the same machine or network as OpenDuct, start OpenDuct with `--allow-private-network`.

## Actions

- **List orders** (`list_orders`): optionally by status, or since a time; every page.
- **Look up an order** (`get_order`).
- **Change an order's status** (`set_order_status`).
- **List customers** (`list_customers`): optionally those matching some text, with an email, or of a role (customers
  by default; `all` for every role); every page.
- **Look up a customer** (`get_customer`): by their id.
- **List products** (`list_products`): optionally those matching some text, with a SKU, of a status or kind, in a
  category, on sale, in or out of stock, or changed since a time; every page. Each has its `price` (what it sells
  for now), `regular_price`, `sale_price`, `on_sale`, `stock_quantity`, `stock_status` and `permalink`. Prices are
  text, in the store's currency, as WooCommerce keeps them. A product with variations (sizes, colours) lists their
  ids in `variations`.
- **Look up a product** (`get_product`): by its id; with `variation_id`, one of its variations, which has a price
  and stock of its own.
- **Change a product** (`update_product`): only what is given - name, SKU, status (`publish`, `draft` ...), prices,
  stock.
- **Set a product's price** (`set_price`): the everyday price, the sale price, or both; `end_sale` takes the sale
  price off.
- **Set a product's stock** (`set_stock`): how many are in stock - sent with stock counting turned on for the
  product, so the number is the one the shop works from - or only `instock`, `outofstock` or `onbackorder`.

The three that change take `variation_id` too, for one variation of a product. The key needs Read/Write.

Not done: a rival shop's public catalogue (its storefront, without a key), creating and deleting products, and
changing many products in one request.

## Triggers

- **A new order** (`new_order`): each order placed, as WooCommerce sends it, signed. Turning the workflow on adds a
  webhook to the store with a secret of its own (the key needs read/write), and turning it off deletes it.

## Tested

Run against a live test account on 2026-11-16 (a WooCommerce 11.3 store, a local one with 105 orders): List orders - all
105, page after page, by status, and since a time - Look up an order and Change an order's status worked; an order that
does not exist and a status WooCommerce does not have were refused in its words. The actions added since, and the
triggers, are tested against recorded exchanges only.

Recorded exchanges from WooCommerce's documented requests and answers (`tests/`).

List customers and Look up a customer were added on 2026-11-28 from WooCommerce's REST API reference
(<https://woocommerce.github.io/woocommerce-rest-api-docs/#customers>, read that day) with recorded exchanges only.

The product actions were added on 2026-12-19 from the same reference (its Products, Product variations and
Pagination sections, read that day) with recorded exchanges only: a list by sale and stock, one of two pages, one by
SKU, a product and a variation, a change, a price and a sale ended, stock by number and by status, and what is
refused before it is sent.

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
