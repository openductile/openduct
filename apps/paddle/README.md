# Paddle

Customers, products, prices, subscriptions and transactions in [Paddle](https://www.paddle.com) Billing.

## Signing in

- **An API key** (`paddle`): in Paddle, **Developer tools → Authentication**, add an API key with the permissions
  your workflows need (reading only, or writing too, for customers, products, prices, subscriptions, transactions
  and adjustments). It is sent as `Authorization: Bearer <key>`.
- **A sandbox API key** (`paddle_sandbox`): the same, from a sandbox account; requests go to
  `sandbox-api.paddle.com`.

This is the Paddle Billing API. Paddle Classic accounts use another API, which this app does not reach.

Amounts are text in the currency's smallest unit (`"1999"` for 19.99), and dates are RFC 3339, as Paddle gives them.

## Actions

- **Find customers** (`list_customers`): Customers, all of them or those of an email, a status or matching some words.
- **Look up a customer** (`get_customer`): One customer, by its id.
- **Create a customer** (`create_customer`): Adds a customer.
- **Update a customer** (`update_customer`): Changes a customer's name, email or language, or archives them; what is left empty stays as it is.
- **Create a customer portal link** (`create_portal_session`): Makes links that sign a customer in to the customer portal, where they see their subscriptions and invoices and change how they pay.
- **List products** (`list_products`): The products of the catalog.
- **Look up a product** (`get_product`): One product, by its id.
- **Create a product** (`create_product`): Adds a product to the catalog; what it costs is a price, made next.
- **List prices** (`list_prices`): The prices of the catalog, all of them or those of a product.
- **Create a price** (`create_price`): Adds a price to a product - an amount, billed once or every so often.
- **Find subscriptions** (`list_subscriptions`): Subscriptions, all of them or those of a customer, a price or a status.
- **Look up a subscription** (`get_subscription`): One subscription, by its id.
- **Change a subscription** (`update_subscription`): Changes what a subscription is for - its prices and quantities - or its next billing date, and says how the difference is billed.
- **Cancel a subscription** (`cancel_subscription`): Cancels a subscription at the end of the billing period, or now.
- **Pause a subscription** (`pause_subscription`): Pauses a subscription at the end of the billing period, or now, until a date when given.
- **Resume a subscription** (`resume_subscription`): Resumes a paused subscription now or on a date.
- **Charge a subscription once** (`charge_subscription`): Bills a one-time price to a subscription, now or with its next bill.
- **Find transactions** (`list_transactions`): Transactions - checkouts, invoices, renewals - all of them or those of a customer, a subscription or a status.
- **Look up a transaction** (`get_transaction`): One transaction with its lines and totals, by its id.
- **Create a transaction** (`create_transaction`): Makes a transaction for a customer - a checkout to send them, or an invoice - for prices of the catalog.
- **Get a transaction's invoice as a PDF** (`get_invoice_pdf`): A link to download the invoice of a billed or completed transaction, good for a short while.
- **Find refunds and credits** (`list_adjustments`): Adjustments - refunds, credits, chargebacks - all of them or those of a customer, a subscription or a transaction.
- **Refund or credit a transaction** (`create_adjustment`): Pays back or credits all or part of a billed or completed transaction; Paddle approves refunds before they are paid.
- **List discounts** (`list_discounts`): The discounts and their codes.
- **List events** (`list_events`): What happened in the account - a transaction completed, a subscription made or canceled - the oldest first.

## Triggers

- **An event** (`event`): each event in the account of the kinds chosen (`events`, with commas, such as
  `transaction.completed,subscription.canceled`; all when empty), asked for every 5 minutes or as the workflow
  says. Paddle keeps events for 90 days.

## Source

Facts (hosts, paths, fields, sign-in) from Paddle's own description of the Paddle Billing API:
<https://github.com/PaddleHQ/paddle-openapi/blob/c8207382fa0fa660620a02a23a6a2806ae8894fb/v1/openapi.yaml>
(Apache-2.0; fetched 2026-11-28), and how webhooks are signed from
<https://developer.paddle.com/webhooks/signature-verification> (2026-11-28). Labels and descriptions are our own
words. The app was started with `openduct app from-openapi` and finished by hand.

## Not done

- Paddle's webhooks: Paddle signs a delivery as `Paddle-Signature: ts=...;h1=...`, its two parts separated by a
  semicolon, which OpenDuct's triggers do not read yet (they read parts separated by commas). The trigger here asks
  for the account's events instead.
- A transaction, a one-time charge and a change to a subscription take one price of the catalog here; several
  prices, and prices made on the spot, are not offered.
- A partial refund or credit takes one line of the transaction.
- Addresses, businesses, discounts' making, reports, notification settings, simulations and the other ~100
  operations of the API (a custom app made from the same description can add them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description's schemas, with made-up values; the refusal, the sandbox,
the partial refund and the trigger's polls written by hand from the description.

```sh
openduct app check apps/paddle --bar 80
openduct app test apps/paddle
```
