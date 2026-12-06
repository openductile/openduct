# Magento 2

Orders, products, stock and customers of a [Magento 2](https://business.adobe.com/products/magento/magento-commerce.html) store (Magento Open Source or Adobe Commerce), on your own site.

## Signing in

**An integration's access token** (`magento`): in the store's Admin, **System → Integrations**, add an integration,
allow it the resources your workflows need (Sales, Catalog, Customers), activate it and copy its **access token**.
It is sent as `Authorization: Bearer <token>`. The credential also takes the store's **REST address**: its address
followed by `/rest/default` (`default` is the store code; another store view has its own), such as
`https://shop.example.com/rest/default`.

A store takes an integration's token on its own only when **Stores → Configuration → Services → OAuth →
Consumer Settings → Allow OAuth Access Tokens to be used as standalone Bearer tokens** is set to Yes (Adobe does not
recommend it; it is what a token alone needs); otherwise the store refuses it.

## Actions

- **Find orders** (`list_orders`): Orders, the newest first - all of them, or those where a field (status, customer_email, created_at ...) has a value.
- **Look up an order** (`get_order`): One order with its items, addresses and payment, by its id.
- **Add a comment to an order** (`add_order_comment`): Adds a comment to an order's history, optionally changing its status and telling the customer.
- **Cancel an order** (`cancel_order`): Cancels an order that has not been invoiced or shipped.
- **Put an order on hold** (`hold_order`): Holds an order so nothing more is done with it for now.
- **Take an order off hold** (`unhold_order`): Releases an order that was on hold.
- **Invoice an order** (`invoice_order`): Makes an invoice for an order - all of it, or the items given - and takes the payment when asked.
- **Ship an order** (`ship_order`): Makes a shipment for an order - all of it, or the items given - with a tracking number when given.
- **Refund an order** (`refund_order`): Makes a credit memo for an order - all of it, or the items given.
- **Find invoices** (`list_invoices`): Invoices, the newest first - all of them, or those where a field (order_id, state, created_at ...) has a value.
- **Find shipments** (`list_shipments`): Shipments, the newest first - all of them, or those where a field (order_id, created_at ...) has a value.
- **Find credit memos** (`list_credit_memos`): Credit memos (refunds), the newest first - all of them, or those where a field (order_id, created_at ...) has a value.
- **Find products** (`list_products`): Products - all of them, or those where a field (name, sku, status, updated_at ...) has a value.
- **Look up a product** (`get_product`): One product, by its SKU.
- **Create a product** (`create_product`): Adds a product to the catalog.
- **Update a product** (`update_product`): Changes a product's name, price, status or weight; what is left empty stays as it is.
- **Look up a product's stock** (`get_stock`): How many of a product are in stock, by its SKU.
- **Set a product's stock** (`set_stock`): Sets how many of a product are in stock, and whether it can be bought.
- **Find customers** (`list_customers`): Customers - all of them, or those where a field (email, lastname, created_at ...) has a value.
- **Look up a customer** (`get_customer`): One customer with their addresses, by their id.
- **Create a customer** (`create_customer`): Adds a customer account.
- **Update a customer** (`update_customer`): Changes a customer's name, email or group; Magento wants email, first and last name sent each time.
- **Get the category tree** (`get_categories`): The store's categories, as a tree from the root.

## Triggers

- **A new order** (`new_order`): each order placed, optionally of one status, asked for every 5 minutes (or as the
  workflow says).
- **An order changed** (`order_changed`): each order when it is placed and each time it changes.
- **A new customer** (`new_customer`): each customer account made.

## Source

Facts (paths, fields, searches) from Adobe's own description of the Commerce REST API, version 2.4.8:
<https://github.com/AdobeDocs/commerce-webapi/blob/5c09cc37102447906ff1510fa1231be54ef1dbef/src/openapi/admin-schema-2.4.8.yaml>
(Apache-2.0; fetched 2026-11-28), and the sign-in from the same repository's pages
(`src/pages/get-started/authentication/gs-authentication-token.md`). Labels and descriptions are our own words. The
app was started with `openduct app from-openapi` and finished by hand.

## Not done

- Webhooks: the description names none; the triggers here ask for the newest orders and customers instead.
- A search takes one condition (a field, a value, how they compare); several conditions at once are not offered.
- An invoice, a shipment or a credit memo takes the whole order or a list of its items; comments on them, packages
  and offline refunds' amounts are not offered.
- Signing each request with OAuth 1.0a, which Adobe recommends for an integration, is not done.
- The app declares no hosts of its own: it reaches the store whose address the credential holds.
- Carts and checkout, categories' and attributes' making, inventory sources, CMS pages, coupons and the other ~500
  operations of the API (a custom app made from the same description can add them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description's schemas, with made-up values; the refusal, a search, a
tracked shipment and the triggers' polls written by hand from the description.

```sh
openduct app check apps/magento --bar 80
openduct app test apps/magento
```
