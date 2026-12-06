# Chargebee

Customers, subscriptions, invoices and payments in [Chargebee](https://www.chargebee.com).

## Signing in

**An API key** (`chargebee`): in Chargebee, **Settings → Configure Chargebee → API keys and webhooks**, add a key
(one that may change things, for the actions that do). The credential takes the key and
your **site's name** - `acme` for `acme.chargebee.com`, `acme-test` for its test site. The key is sent as the user
name of HTTP basic sign-in, with no password.

Dates are Unix times in seconds, and amounts are in the currency's smallest unit (cents), as Chargebee gives them.

## Actions

- **Find customers** (`list_customers`): Customers, all of them or those of an email or a company, or made or changed since a moment.
- **Look up a customer** (`get_customer`): One customer, by its id.
- **Create a customer** (`create_customer`): Adds a customer, with a billing address when given.
- **Update a customer** (`update_customer`): Changes a customer's name, contact details or billing settings; what is left empty stays as it is.
- **Update a customer's billing address** (`update_billing_address`): Changes the billing address and VAT number invoices are made out to.
- **Find subscriptions** (`list_subscriptions`): Subscriptions, all of them or those of a customer, a status or a plan's price, or changed since a moment.
- **Look up a subscription** (`get_subscription`): One subscription, by its id.
- **Create a subscription** (`create_subscription`): Subscribes a customer to a plan's price, with an addon or a charge when given.
- **Change a subscription** (`update_subscription`): Changes a subscription's plan, quantity or settings, now or at the end of the term.
- **Cancel a subscription** (`cancel_subscription`): Cancels a subscription now, at the end of the term, or on a date.
- **Pause a subscription** (`pause_subscription`): Pauses a subscription now, at the end of the term, or on a date.
- **Resume a subscription** (`resume_subscription`): Resumes a paused subscription now or on a date.
- **Reactivate a subscription** (`reactivate_subscription`): Starts a cancelled subscription again.
- **Find invoices** (`list_invoices`): Invoices, all of them or those of a customer, a subscription or a status, or dated or changed since a moment.
- **Look up an invoice** (`get_invoice`): One invoice with its lines, by its id.
- **Get an invoice as a PDF** (`get_invoice_pdf`): A link to download the invoice as a PDF, good for a short while.
- **Void an invoice** (`void_invoice`): Marks an invoice as void; it is no longer owed.
- **Charge an invoice** (`collect_invoice_payment`): Charges what an invoice still owes to the customer's payment method.
- **Refund an invoice** (`refund_invoice`): Pays back all or part of what was paid for an invoice, with a credit note.
- **Find payments and refunds** (`list_transactions`): Transactions - payments, refunds, authorizations - all of them or those of a customer, a subscription, a kind or a status.
- **List plans, addons and charges** (`list_items`): The items of the product catalog - plans, addons, charges.
- **List prices** (`list_item_prices`): The prices of plans, addons and charges - what a subscription is made of.
- **Find credit notes** (`list_credit_notes`): Credit notes, all of them or those of a customer or a status, or dated since a moment.
- **List events** (`list_events`): What happened in the account - a subscription made, a payment taken or failed, an invoice made - the newest first.
- **Create a checkout page for a new subscription** (`create_checkout`): Makes a hosted page where a customer subscribes and pays; send them its address.

## Triggers

- **An event** (`event`): each event in the account of the kinds chosen (`events`, with commas, such as
  `subscription_created,payment_failed`; all when empty), asked for every 5 minutes or as the workflow says. A
  run gets the event, with the customer, subscription, invoice or transaction it is about in `content`.

## Source

Facts (hosts, paths, fields, sign-in) from Chargebee's own API description, API v2 with product catalog 2.0:
<https://github.com/chargebee/openapi/blob/345a57f5a179bfafd2e186d8c2d02f7c133ac4a8/spec/chargebee_api_v2_pc_v2_spec.json>
(MIT licence; fetched 2026-11-28). Labels and descriptions are our own words. The app was started with
`openduct app from-openapi` and finished by hand: the filters (`email[is]`, `updated_at[after]`) and the fields
Chargebee nests in a form (`billing_address[city]`, `subscription_items[item_price_id][0]`).

## Not done

- Chargebee's webhooks: its deliveries are not signed (an address may be given a user name and password), which
  OpenDuct's triggers do not take. The trigger here asks for the account's events instead.
- A subscription takes one plan and one addon or charge here; more items, tiers, discounts, a shipping address and
  contract terms are not offered.
- Filters take one value each (`is`, `after`); Chargebee's other comparisons (`is_not`, `starts_with`, `between`)
  are not offered, besides the events' kinds.
- Sites on product catalog 1.0 (plans and addons rather than items): subscriptions there are made and changed
  through other operations.
- Quotes, coupons, payment methods, usages, estimates and the other ~500 operations of the API (a custom app made
  from the same description can add them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description's schemas, with made-up values; the filters, pages, nested
form fields, the refusal and the trigger's polls written by hand from the description.

```sh
openduct app check apps/chargebee --bar 80
openduct app test apps/chargebee
```
