# Cashfree

[Cashfree Payments](https://www.cashfree.com/) in India: orders and payment links to collect money, an order's
payments and settlement read, refunds; and, with a Payouts account, money sent to a bank account or UPI id and its
status read.

## Source

Written by hand from Cashfree's API reference, <https://www.cashfree.com/docs/api-reference>, read on 2026-12-19:

- **Payments**: the API description 2026-01-01 (<https://www.cashfree.com/docs/openapi/payments/v2026-01-01.yaml>,
  the version the reference names as current): Create Order, Get Order, Get Payments for an Order, Create Refund,
  Create Payment Link and Get Settlements by Order ID.
- **Payouts**: the pages Standard Transfer V2 and Get Transfer Status V2 with the API descriptions they carry
  (version 2024-01-01), Getting Started, and 2FA - IP Whitelisting and Public Keys.

Labels and descriptions are our own words.

## Signing in

The payment gateway and Payouts are two products with keys of their own, so there are two kinds of credential, each
also for the sandbox:

- **Payment gateway API keys** (`cashfree`; `cashfree_sandbox` for testing): the app id and secret key from the
  Merchant Dashboard, **Payment Gateway** > **Developers** > **API Keys**. Requests go to
  `https://api.cashfree.com/pg` with `x-api-version: 2026-01-01`.
- **Payouts API keys** (`cashfree_payouts`; `cashfree_payouts_sandbox`): the client id and secret from **Payouts** >
  **Developers** > **API Keys**. Requests go to `https://api.cashfree.com/payout` with `x-api-version: 2024-01-01`.

**Payouts in production also need the sending server's address allowed.** Under **Payouts** > **Developers** >
**Two-Factor Authentication**, choose **IP Whitelist** and add the public IPv4 address the workflows' requests leave
from (25 at most); otherwise Cashfree rejects every request. Cashfree's other method, a signature in
`x-cf-signature`, is not done here (see Not done). The sandbox needs neither.

An action asked with the other product's keys is refused before anything is sent.

## Actions

With payment gateway keys:

- **Create an order** (`create_order`): gives `payment_session_id`, which a checkout page pays with.
- **Look up an order** (`get_order`), **List an order's payments** (`get_payments`) and **Look up an order's
  settlement** (`get_settlements`).
- **Refund an order** (`create_refund`): within six months of the payment.
- **Create a payment link** (`create_payment_link`): `link_url` is the link; Cashfree texts or e-mails it when
  `send_sms` or `send_email` is true.

With Payouts keys:

- **Send a payout** (`create_transfer`): to a `beneficiary_id` added in Cashfree before, or to a name with a bank
  account and IFSC, or a UPI id. The request is taken first (`status` `RECEIVED`) and paid later. **After an answer
  of 500 or more, or none, do not send it again**: read its status first. The `transfer_id` is your own and must be
  new each time.
- **Look up a payout** (`get_transfer`): by `transfer_id` or `cf_transfer_id`. `status` ends as `SUCCESS`, `FAILED`,
  `REJECTED`, `MANUALLY_REJECTED` or `REVERSED`, with `status_code` and `status_description` saying why; `APPROVAL_PENDING` waits for
  someone in the Merchant Dashboard. A failed payout is an answer, not a refusal: check `status`.

## Not done

- Payouts' signature method (`x-cf-signature`): the client id and the time, encrypted with Cashfree's public key
  (RSA, OAEP) on each request, which an app's definition cannot make. Use the IP whitelist.
- Beneficiaries added or removed, batch transfers, balances, Cashgram; subscriptions, split settlements, disputes,
  customers and tokens; and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (2026-12-19): `tests/` - each action, both products' addresses and the sandbox's,
two refusals in the reference's own words, and a payout asked with the wrong keys. The payout answers are the
reference's own examples; the rest is made-up data in the description's shapes.

```sh
openduct app check apps/cashfree --bar 80
openduct app test apps/cashfree
```
