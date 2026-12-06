# Mollie

Payments, refunds, payment links, customers and subscriptions in [Mollie](https://www.mollie.com).

## Signing in

- **An API key** (`mollie`): in Mollie's dashboard, under the developers' pages, copy the profile's **live API
  key** (`live_...`), or its **test API key** (`test_...`) to try things out without money moving. It is sent as
  `Authorization: Bearer <key>`.
- **An organization access token** (`mollie_token`): an `access_...` token, needed only for the **event** trigger,
  which adds a webhook to the account (the token needs `webhooks.write`). Used for the actions too, Mollie wants a
  profile named for some of them, which this app does not send: keep an API key for the actions.

Amounts are text with the currency's decimals (`10.00`), and a currency (`EUR`), as Mollie takes them.

## Actions

- **Create a payment** (`create_payment`): Makes a payment for the customer to pay; send them to the checkout address it gives.
- **List payments** (`list_payments`): The payments of the account, the newest first.
- **Look up a payment** (`get_payment`): One payment and its status, by its id.
- **Update a payment** (`update_payment`): Changes a payment's description, addresses or your own fields.
- **Cancel a payment** (`cancel_payment`): Cancels a payment that can still be cancelled.
- **Refund a payment** (`create_refund`): Pays back all or part of a payment.
- **List a payment's refunds** (`list_payment_refunds`): The refunds of one payment.
- **List refunds** (`list_refunds`): The refunds of the account, the newest first.
- **Capture a payment** (`capture_payment`): Takes the money of a payment that was only authorized, all of it or part.
- **List chargebacks** (`list_chargebacks`): The payments customers disputed with their bank, the newest first.
- **Create a payment link** (`create_payment_link`): Makes a link to send a customer, where they pay an amount - or one of their own choosing when none is given.
- **Look up a payment link** (`get_payment_link`): One payment link, by its id; it says when it was paid.
- **Create a customer** (`create_customer`): Adds a customer, to pay again later or to subscribe.
- **List customers** (`list_customers`): The customers of the account, the newest first.
- **Look up a customer** (`get_customer`): One customer, by its id.
- **Update a customer** (`update_customer`): Changes a customer's name, email, language or your own fields.
- **List a customer's mandates** (`list_mandates`): The permissions a customer gave to charge them again - a card, a direct debit.
- **Create a subscription** (`create_subscription`): Charges a customer an amount every so often; the customer needs a valid mandate.
- **List a customer's subscriptions** (`list_customer_subscriptions`): The subscriptions of one customer.
- **List subscriptions** (`list_subscriptions`): The subscriptions of all customers, the newest first.
- **Look up a subscription** (`get_subscription`): One subscription of a customer, by its id.
- **Cancel a subscription** (`cancel_subscription`): Stops a subscription; no more charges are made.
- **List payment methods** (`list_methods`): The ways to pay that are turned on for the account.
- **List balances** (`list_balances`): The money Mollie holds for the account, in each currency.
- **List settlements** (`list_settlements`): The payouts to the account's bank, the newest first.

## Triggers

- **A new payment** (`new_payment`): each payment made in the account, asked for every 5 minutes (or as the
  workflow says).
- **A payment paid** (`payment_paid`): each payment that has been paid, looked for among the newest 250 payments.
- **An event Mollie sends** (`event`): each event of the kinds chosen (`events`, with commas, such as
  `payment-link.paid`; `*` for all). Turning the workflow on creates a webhook for its address and keeps the secret
  Mollie makes for it; each delivery's `X-Mollie-Signature` (`sha256=` and the HMAC-SHA256 of the body) is checked.
  Turning it off deletes the webhook. A webhook added by hand in Mollie works too: put its secret in the
  credential.

## Source

Facts (hosts, paths, fields, sign-ins) from Mollie's own API description:
<https://github.com/mollie/openapi/blob/3091be9d08794a80ccf7b9ebf00727a1757edad0/specs.yaml> (fetched 2026-11-28;
the repository states no licence, so the labels and descriptions here are our own words), and how deliveries are
signed from <https://docs.mollie.com/reference/webhooks-best-practices> (2026-11-28). The app was started with
`openduct app from-openapi` and finished by hand.

## Not done

- The address given with one payment (`webhookUrl`), which Mollie calls with only the payment's id and no
  signature: the polling triggers stand in for it.
- Signing in at Mollie (OAuth, "Mollie Connect") and what it is for: clients, profiles, onboarding, application
  fees, test mode by parameter.
- A payment's lines and addresses, Klarna-style captures by line, and routing to connected accounts.
- Sales invoices, balances' reports, terminals, payouts and the other ~110 operations of the API (a custom app made
  from the same description can add them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description's schemas, with made-up values; the refusals, the pages and
the triggers written by hand, the signed delivery signed as Mollie documents with a tool of our own.

```sh
openduct app check apps/mollie --bar 80
openduct app test apps/mollie
```
