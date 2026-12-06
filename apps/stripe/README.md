# Stripe

Customers, payments and refunds in [Stripe](https://stripe.com).

## Signing in

In Stripe's Dashboard, **Developers → API keys**: use a **restricted key** with only what your workflows need
(Customers: write; PaymentIntents: read; Refunds: write), or the secret key. Add it under Credentials as a Stripe
credential.

## Actions

- **Create a customer** (`create_customer`): email, and optionally name, phone, a note.
- **Find customers by email** (`find_customers`).
- **Look up a customer** (`get_customer`): by id, with their email, phone and name; a deleted customer comes back
  with `deleted: true`. From Stripe's [Retrieve a customer](https://docs.stripe.com/api/customers/retrieve), read
  2026-12-04. Tested with recorded exchanges only (added 2026-12-04).
- **List payments** (`list_payments`), optionally one customer's, or those made between two times: every page.
- **List balance transactions** (`list_balance_transactions`): what moved the balance between two times - payments,
  refunds, disputes, Stripe's fees, payouts - with amount, fee and net in cents, type and reporting category; every
  page. Only one currency's, or one type's, if given.
- **A checkout's items** (`checkout_line_items`): what a Checkout Session sold, each with its quantity and amounts
  in cents (before discounts, discount, tax, total); every page. Tested with a recorded exchange only (added
  2026-12-03).
- **List events** (`list_events`): of one type (such as `customer.subscription.deleted`) since a time, with the
  object as it was; Stripe keeps them 30 days; every page.
- **Look up an event** (`get_event`): one event by its id, as Stripe keeps it for 30 days - looking up an event a
  webhook delivered confirms it came from Stripe. Tested with recorded exchanges only (added 2026-12-04).
- **Refund a payment** (`refund_payment`): all of it, or an amount in cents.
- **Make a draft invoice** (`create_invoice`): for a customer, paid from the invoice Stripe emails, due so many days
  after it is sent, with a note and your reference; it stays a draft until someone finalizes and sends it in Stripe.
  **Add a line to an invoice** (`add_invoice_item`): an amount in cents, its currency and what it is for, on a draft
  invoice. The key needs Invoices: write. Tested with recorded exchanges only (added 2026-12-04).

## Triggers

- **An event** (`event`): each event of the kinds chosen (`events`, separated by commas, or `*`), signed by Stripe.
  Turning the workflow on adds its address to the account's webhook endpoints (the key needs Webhook Endpoints:
  write) and keeps the signing secret Stripe gives, sealed, for that workflow; turning it off deletes the endpoint.
  An endpoint added by hand in Stripe works too: put its signing secret (`whsec_...`) in the credential.

## Tested

Run against a live test account on 2026-11-16 (Stripe in test mode): List payments, Find customers by email and Create a
customer worked; a refund of a payment that does not exist was refused in Stripe's words. A refund of a real payment,
and the triggers, are tested against recorded exchanges only.

Recorded exchanges from Stripe's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
