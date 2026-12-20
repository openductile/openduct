# Flutterwave

Payments in [Flutterwave](https://flutterwave.com): transactions listed and verified, a checkout link made, a
transfer sent to a bank account, a bank account's holder looked up and the wallet balances read.

## Source

Written by hand from Flutterwave's v3 API reference, read on 2026-12-19: the description at
<https://developer.flutterwave.com/api/v3/openapi.json>, and the pages Authentication
(<https://developer.flutterwave.com/docs/authentication>), Get Multiple Transactions, Verify a Transaction,
Initiate a Transfer, Checkout (<https://developer.flutterwave.com/api/charge/standard>), Get Multiple Wallet
Balances and Resolve Account Details. Labels and descriptions are our own words.

## Signing in

The **secret key** from the Flutterwave dashboard, under Settings, API keys. It is sent as
`Authorization: Bearer ...`. In test mode the dashboard shows test keys, which move no real money. The secret key
can do anything on the account: keep it for server-side use.

This is Flutterwave's v3 API; its v4 API is not reached.

## Actions

- **List transactions** (`list_transactions`): `from` and `to` (dates) are required; every page, up to 20.
- **Verify a transaction** (`verify_transaction`): by the transaction's id.
- **Send a transfer** (`create_transfer`): to a bank account, from your balance. `reference` is required here:
  v3 transfers have no idempotency key, and Flutterwave refuses a reference it has seen, which is what keeps a
  transfer from being sent twice. A transfer is queued: its `status` starts as `NEW`.
- **Create a checkout link** (`create_payment_link`): `tx_ref`, `amount` and `customer_email` are required. The
  step gives `{link, tx_ref}`.
- **List balances** (`list_balances`). What Check asks.
- **Look up a bank account's holder** (`resolve_account`).

## Limits

- Transfers that need the sender's and the beneficiary's details (cash pickup, some countries' bank accounts,
  mobile money) need fields this action does not send.
- Charging a card or an account directly, refunds, payment plans, subaccounts, virtual accounts and cards, bill
  payments, beneficiaries, a transfer's status and webhooks are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (transactions over two pages) and a refusal (401, the reference's
own example), with made-up data shaped as the reference's examples.

```sh
openduct app check apps/flutterwave --bar 80
openduct app test apps/flutterwave
```
