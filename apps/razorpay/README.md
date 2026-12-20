# Razorpay

Payments with [Razorpay](https://razorpay.com): orders made, looked up and listed, payments listed, looked up and
captured, refunds made, and the settlements paid out to your bank.

## Source

Written by hand from Razorpay's API reference, read on 2026-12-19: Create an Order
(<https://razorpay.com/docs/api/orders/create/>), Fetch All Orders
(<https://razorpay.com/docs/api/orders/fetch-all/>), Fetch an Order With ID
(<https://razorpay.com/docs/api/orders/fetch-with-id/>), Fetch All Payments
(<https://razorpay.com/docs/api/payments/fetch-all-payments/>), Fetch a Payment With ID
(<https://razorpay.com/docs/api/payments/fetch-with-id/>), Capture a Payment
(<https://razorpay.com/docs/api/payments/capture/>), Create a Normal Refund
(<https://razorpay.com/docs/api/refunds/create-normal/>) and Fetch All Settlements
(<https://razorpay.com/docs/api/settlements/fetch-all/>). Labels and descriptions are our own words.

## Signing in

A **Key ID** and its **Key Secret** from the Razorpay Dashboard, sent as HTTP basic. Test-mode keys reach test data,
live-mode keys real payments: a credential for each.

## Actions

Amounts are in the currency's smallest unit: `29900` is INR 299.00. Times are seconds since 1970.

- **Create an order** (`create_order`): `amount`, `currency`, and a `receipt` Razorpay takes once only.
- **Look up an order** (`get_order`), **List orders** (`list_orders`).
- **List payments** (`list_payments`), **Look up a payment** (`get_payment`).
- **Capture a payment** (`capture_payment`): for the amount and currency it was authorised for.
- **Refund a payment** (`create_refund`): the whole payment when no amount is given.
- **List settlements** (`list_settlements`): what Check asks.

Lists read 100 a page with `skip`, up to 1,000 records.

## Limits

- **A refund is safe to try again**: it carries a key in `X-Refund-Idempotency`, which Razorpay's reference says it
  honours for a repeat with the same body. An order is guarded by its `receipt`: a second order with the same
  receipt is refused as a duplicate. A capture is not repeated on its own.
- Razorpay refuses an order older than 180 days on look-up, and points to its reports.
- Partial payments, cash on delivery fees, an order's payments read with it (`expand[]`) and the rest of
  Razorpay's API are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (payments over two pages by `skip`) and two refusals (400, both the
reference's own examples), with made-up ids, an example.com address and a made-up phone number in the shapes of the
reference's sample answers.

```sh
openduct app check apps/razorpay --bar 80
openduct app test apps/razorpay
```
