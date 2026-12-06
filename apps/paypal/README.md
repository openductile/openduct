# PayPal

Orders paid with [PayPal](https://www.paypal.com): created, looked up, and their payment taken once the buyer
approves.

## Signing in

In the PayPal Developer Dashboard, **Apps & Credentials**: create an app (Live, or Sandbox to test) and copy its
**Client ID** and **Secret** into a PayPal credential (or a PayPal sandbox one). OpenDuct trades them for a token as
it needs one; nothing else is asked.

## Actions

- **List transactions** (`list_transactions`): payments, refunds and fees between two times (31 days at most), with
  the payer and the items when asked; every page. Needs the app's Transaction Search permission (scope
  `https://uri.paypal.com/services/reporting/search/read`); a transaction shows up to three hours after it happened.
  Written by hand from PayPal's Transaction Search API description (version 1.10, read 2026-12-03); tested with a
  recorded exchange only (added 2026-12-03).
- **Create an order to pay** (`create_order`): the amount and currency; the answer's `approve` link is where the buyer
  pays.
- **Look up an order** (`get_order`).
- **Take the payment of an approved order** (`capture_order`).

## Tested

Run against a live test account on 2026-11-16 (PayPal's sandbox): the token from the client ID and secret, Create an
order and Look up an order worked; capturing an order no buyer approved was refused with PayPal's reason
(ORDER_NOT_APPROVED). A capture after a buyer approves is tested against recorded exchanges only.

Recorded exchanges from PayPal's documented requests and answers (`tests/`).
