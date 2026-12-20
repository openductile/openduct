# Xendit

Payments in Southeast Asia with [Xendit](https://www.xendit.co): a payment link made for a customer and its status
read, money paid out to a bank account or wallet, and the account's balance.

## Source

Written by hand from Xendit's API reference, read on 2026-12-19, each page with its API description: Create a
session (<https://docs.xendit.co/apidocs/create-session>), Get the status of a session
(<https://docs.xendit.co/apidocs/get-session>), Cancel a session (<https://docs.xendit.co/apidocs/cancel-session>),
Create Payout (<https://docs.xendit.co/apidocs/create-payout-v3>), Get Payout by ID
(<https://docs.xendit.co/apidocs/get-payout-v3-by-id>), Cancel Payout
(<https://docs.xendit.co/apidocs/cancel-payout>) and Get balance (<https://docs.xendit.co/apidocs/get-balance>).
Labels and descriptions are our own words.

## Signing in

A **secret API key** from the Xendit dashboard, sent as the user name of HTTP basic with no password. Payouts need
a key with the Money-out permission. A test key reaches test mode, a live key real money.

## Actions

- **Create a payment link** (`create_payment_link`): a one-time payment on Xendit's hosted page; send the customer
  to `payment_link_url`. Give `customer_id` or `customer`.
- **Look up a payment link** (`get_payment_link`), **Cancel a payment link** (`cancel_payment_link`).
- **Create a payout** (`create_payout`): `recipient` with its `account_details` and `address`; amounts in the
  currency's smallest unit; `source_amount` or `destination_amount`, never both.
- **Look up a payout** (`get_payout`), **Cancel a payout** (`cancel_payout`).
- **Get the balance** (`get_balance`): what Check asks.

## Limits

- **Invoices are gone from this app.** Xendit's reference no longer has its invoice addresses and calls invoices
  legacy; a payment link (a Payment Session) takes their place, so `create_invoice`, `get_invoice` and
  `list_invoices` are replaced by the three payment link actions. A payout's inputs changed with Xendit's current
  payouts (`/v3/payouts`).
- **A payout is safe to try again**: it carries a key in `idempotency-key`, and Xendit's reference says the same
  key with the same body gives the first payout back. A payment link is not: a step that may have arrived is not
  sent again on its own.
- A sender (for financial institutions), receipt e-mails, underlying documents, saved payment methods,
  subscriptions, payment requests, refunds, transactions and reports, and sub-accounts (`for-user-id`) are not
  done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action and two refusals (401 and 409, both the reference's own words), with
a made-up shop, customer and accounts shaped as the reference's schemas and examples.

```sh
openduct app check apps/xendit --bar 80
openduct app test apps/xendit
```
