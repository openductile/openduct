# Shopify

Orders and customers of a [Shopify](https://www.shopify.com) store.

## Signing in

Two ways, both giving the store's name (`mystore` of `mystore.myshopify.com`):

- **An app's client ID and secret** (a Shopify app credential) - the way for new apps. In Shopify's
  [Dev Dashboard](https://dev.shopify.com/dashboard), create an app with the Admin API scopes `read_orders`,
  `read_customers` and `write_customers` (and `read_products`, `write_products` and `write_files` for products and
  their pictures, `write_orders` for refunds, `read_shopify_payments_payouts` for payouts), release a version, and install it on the store (the store must belong to the
  same organisation). Copy its **Client ID** and **Secret** from its settings. OpenDuct asks the store for a token as
  it needs one (each lasts a day).
- **An Admin API access token** (`shpat_...`, a Shopify credential), from a custom app made in the store's admin
  before 2026.

## Actions

- **List orders** (`list_orders`): open by default, or closed, cancelled, any; since a time; every page.
- **Find orders** (`find_orders`): as the admin's search finds them - `name:1001`, `email:ann@example.com` or any
  words - the newest first, with payment and delivery status, total and tracking (the Admin GraphQL API; the last 60
  days unless the app may read all orders). Tested with a recorded exchange only (added 2026-12-03).
- **Look up an order** (`get_order`): one order by its id (the number in its admin address), with its customer, items,
  totals, addresses and statuses.
- **Archive an order** (`close_order`): closed, as the admin's Archive does. **Delete an order** (`delete_order`): for
  good - only the orders Shopify lets go (test orders; orders paid by hand or made through the API), archived or
  cancelled first; needs the write_orders scope and the delete_orders permission. Shopify documents `orderDelete` in
  its current API; check it on this app's API version before relying on it. Tested with recorded exchanges only
  (added 2026-12-04).
- **List products** (`list_products`): the most recently changed first, with their description as text, vendor, type,
  tags, status, price range, store address and main picture; all of them, or those a search finds (`status:active`,
  `updated_at:>2026-11-01T00:00:00Z`, words); every page (the Admin GraphQL API). Tested with a recorded exchange
  only (added 2026-12-03).
- **Look up a product** (`get_product`): its description, vendor, type, tags, status and pictures with their alt text.
- **List product variants** (`list_variants`): each variant's SKU, price, compare-at price, sellable quantity, whether
  it may be sold when none is left, whether it is for sale now, and its product's title and status; all of them or
  those a search finds (`sku:ARC-BRASS-01`, `updated_at:>2026-12-01T00:00:00Z`); every page. From Shopify's
  [productVariants](https://shopify.dev/docs/api/admin-graphql/2026-10/queries/productVariants) and
  [ProductVariant](https://shopify.dev/docs/api/admin-graphql/2026-10/objects/ProductVariant) pages, read 2026-12-04;
  needs read_products. Tested with a recorded exchange only (added 2026-12-04).
- **Change a product** (`update_product`): its description, tags or search listing.
- **Set pictures' alt text** (`set_alt_text`): read aloud by screen readers.
- **List payouts** (`list_payouts`): Shopify Payments' payouts since a day, with what each nets; every page.
- **Look up an order's payments** (`order_payments`): its totals, paid and refunded, and its payment transactions.
- **Refund an order** (`refund_order`): money back against one of its payments, with a note; Shopify e-mails the
  customer unless told not to. Items are not restocked. Shopify asks each refund for a key of its own (required since
  API version 2026-04): give `key` (a return's or a request's id) and a refund sent again with it is not made twice;
  left empty, each request makes a new one.
- **Add tags** (`add_tags`): to an order, a customer, a product or a draft order, keeping those it has (needs the
  write scope of that kind, such as write_orders). Tested with a recorded exchange only (added 2026-12-03).
- **Add to an order's note** (`add_order_note`): a line after what the note holds (a line it holds already is not
  added twice; needs write_orders). Tested with recorded exchanges only (added 2026-12-03).
- **Set a variant's price** (`set_price`): the price of the variant with this SKU, and its compare-at price when
  one is given - found by the SKU first; a SKU no variant has, or more than one has, changes nothing and says so
  (needs read_products and write_products; Shopify's *productVariants* and *productVariantsBulkUpdate*, read
  2026-12-04; tested with recorded exchanges only).
- **Look up a customer** (`get_customer`): by id, with their number of orders in all, amount spent and tags (needs
  read_customers). Tested with a recorded exchange only (added 2026-12-03).
- **Find customers** (`find_customers`): as the admin's search finds them - `tag:test`, `email:...`,
  `customer_date:>=2026-12-01`, `orders_count:0` - the newest first, with their number of orders and tags (needs the
  read_customers scope). **Delete a customer** (`delete_customer`): for good, only one who never placed an order
  (needs write_customers). Tested with recorded exchanges only (added 2026-12-04).
- **Add a customer** (`create_customer`): a new customer with their email, first and last name and tags; their id
  comes back. An email the store already has is refused.

## Triggers

- **A customer's email consent changed** (`email_consent`): each time a customer agrees to marketing email or
  withdraws (the `customers_email_marketing_consent/update` webhook), with their id, email address and the consent's
  state. Needs the read_customers scope. Tested with a recorded delivery only (added 2026-12-03).
- **A new order** (`new_order`), **An order paid** (`order_paid`), **A new customer** (`new_customer`), **A new product** (`new_product`): each as Shopify
  sends it, signed with the app's secret. Turning the workflow on adds the webhook to the store, and turning it off
  deletes it. With an Admin API access token, the credential needs the app's **API secret key** (it signs the
  webhooks); an app's client ID and secret sign in already with it.
- **An order shipped** (`order_shipped`): each shipment of an order (Shopify's `fulfillments/create`), with its
  carrier, tracking number and link, items and destination; an order sent in two parcels starts two runs. Set up and
  signed as the triggers above. Tested with recorded deliveries only (added 2026-12-03).
- **A shipment's tracking changed** (`shipment_update`): each change to a shipment (Shopify's `fulfillments/update`),
  most often its tracking status (`shipment_status`: in_transit, out_for_delivery, delivered...), with the order's id,
  carrier, tracking number and link. Set up and signed as the triggers above (written from Shopify's webhook topics
  reference, read 2026-12-04; tested with recorded deliveries only).

## API version

Admin API **2026-10**, the newest stable version on 2026-12-16 (Shopify's
[versioning page](https://shopify.dev/docs/api/usage/versioning): supported until 2027-10-16). It was 2025-01 until
2026-12-16, a version Shopify no longer serves: each request was answered as the oldest version still served. The move
changed three things here: a refund carries an idempotency key; a customer's address is read from
`defaultEmailAddress` (`Customer.email` is deprecated) and still given as `email`; and a search's lower time bound is
written `>=`, as an exclusive `>` skips the whole second since 2026-10. *List orders*, *Look up an order*, *List
payouts*, *Add a customer* and the triggers' webhooks use the REST Admin API, which Shopify calls legacy (since
2024-10) but still serves at 2026-10; in transit payouts count as `scheduled` since 2025-04. Checked against
Shopify's reference pages and recorded exchanges only, not a live store, on 2026-12-16.

## Tested

Run against a live test account on 2026-11-16 (a development store, signed in with an app's client ID and secret, the
token asked of the store itself): List orders, Get an order and Create a customer worked. The access-token sign-in and
the triggers are tested against recorded exchanges only.

Recorded exchanges from Shopify's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
