# Shopware

Orders, products and customers of a [Shopware 6](https://www.shopware.com) shop, through its Admin API.

## Signing in

**An integration's access key** (`shopware`): in the shop's Administration, **Settings → System → Integrations**,
add an integration and copy its **access key ID** and **secret access key** (the secret is shown once). The
credential also takes the shop's name: `acme` for `acme.shopware.store`. A token is asked of the shop
(`/api/oauth/token`, client credentials) whenever one is needed.

**Only shops at `<name>.shopware.store`** (Shopware's own hosting) can be reached - see Not done.

Ids are Shopware's 32 letters and digits, not the order, product or customer numbers people see; find a record by
its number with a search (`field: orderNumber`).

## Actions

- **Find orders** (`search_orders`): Orders, the newest first - all of them, or those where a field (orderNumber, orderCustomer.email, stateMachineState.technicalName ...) has a value.
- **Look up an order** (`get_order`): One order, by its id.
- **Change an order's state** (`change_order_state`): Moves an order to another state - in progress, done, cancelled, open again - by the transition's name.
- **Change an order's payment state** (`change_payment_state`): Moves an order's payment (its transaction) to another state - paid, refunded, cancelled - by the transition's name.
- **Change an order's delivery state** (`change_delivery_state`): Moves an order's delivery to another state - shipped, returned, cancelled - by the transition's name.
- **Find order payments** (`search_order_transactions`): Orders' payments (transactions) - all of them, or those where a field (orderId, paymentMethodId ...) has a value.
- **Find products** (`search_products`): Products, the newest first - all of them, or those where a field (productNumber, name, active, manufacturerId ...) has a value.
- **Look up a product** (`get_product`): One product, by its id.
- **Update a product** (`update_product`): Changes a product's name, description, stock or whether it is sold; what is left empty stays as it is.
- **Find customers** (`search_customers`): Customers, the newest first - all of them, or those where a field (email, customerNumber, lastName ...) has a value.
- **Look up a customer** (`get_customer`): One customer, by their id.
- **Update a customer** (`update_customer`): Changes a customer's name, email or whether their account is active; what is left empty stays as it is.
- **Find categories** (`search_categories`): Categories - all of them, or those where a field (name, parentId, active ...) has a value.
- **Find manufacturers** (`search_manufacturers`): Product manufacturers - all of them, or those where a field (name ...) has a value.
- **Get the shop's Shopware version** (`get_version`): The version of Shopware the shop runs; a quick check that the credential works.

## Triggers

- **A new order** (`new_order`): each order placed, asked for every 5 minutes (or
  as the workflow says).
- **A new customer** (`new_customer`): each customer account made.

## Source

Facts (paths, fields, the search's shape, the token address) from Shopware's own description of the Admin API:
<https://github.com/shopware/frontends/blob/eba91008eff20118b67268f20ab5c2fa6359d86d/packages/api-client/api-types/adminApiSchema.json>
(MIT licence; fetched 2026-11-28). Labels and descriptions are our own words. The app was started with
`openduct app from-openapi` and finished by hand.

## Not done

- **A shop on its own domain** (most Shopware shops): OpenDuct asks for a client-credentials token only at one of
  the app's declared hosts, and a shop of your own can be anywhere. Until the engine can take the token address
  from the credential for an app with no hosts of its own, only `*.shopware.store` shops work.
- The token is asked for with a form, as OAuth 2.0 has it; Shopware's description shows the request as JSON.
- Webhooks: the description names none this app could register; the
  triggers here ask for the newest orders and customers instead.
- What comes with a record (`associations`) must be given a setting of its own, such as `{lineItems: {limit: 100}}`:
  OpenDuct leaves an empty record out of what it sends.
- A search takes one condition (a field equal to a value); ranges, several conditions, and aggregations are not
  offered.
- Making orders, products and customers (they need many ids of the shop's own: tax, currency, sales channel,
  addresses), documents, media, and the other ~1,400 operations of the API (a custom app made from the same
  description can add them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): those of the look-ups and changes made from the API description's schemas, those of the
searches, the refusal and the triggers' polls written by hand from the description, all with made-up values.

```sh
openduct app check apps/shopware --bar 80
openduct app test apps/shopware
```
