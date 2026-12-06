# GoCardless

Direct Debit payments in [GoCardless](https://gocardless.com): payments read and listed, a failed one retried, their
mandates and customers read, and the account's events listed or received as they happen - such as each failed
payment offered to a person to retry, then handed over when it keeps failing.

## Source

Written by hand from GoCardless's API reference, read on 2026-12-04: its OpenAPI description (version 2015-07-06,
linked from <https://docs.gocardless.com/api-reference/>) and the Payment, Mandate, Customer and Event pages
(<https://docs.gocardless.com/docs/api-reference/payment> and beside it), with the `GoCardless-Version: 2015-07-06`
header, the live and sandbox addresses, the `{error: {message, errors}}` refusals, and the webhooks guide. Labels and
descriptions are our own words.

**One difference in GoCardless's reference:** the Payment page's request example for **Retry a payment** sends its fields under
`data`, while the schema beside it names that key `payments`. This app sends `data`, as the example does.

## Signing in

**An access token**: in GoCardless, **Developers → Create → Access token**. Choose **read-only** unless a workflow
is to retry payments: only **Retry a failed payment** needs read-write. Use the `gocardless_sandbox` sign-in with a
sandbox token (from manage-sandbox.gocardless.com) to try a workflow without real money. For the trigger, also the
webhook endpoint's **secret** (below).

## Actions

- **Get a payment** (`get_payment`, the default): its amount in the currency's smallest unit (4800 is 48.00), status,
  charge date, description, reference, and its mandate.
- **List payments** (`list_payments`): of one status, mandate or customer, or made since a time; up to 5,000.
- **Retry a failed payment** (`retry_payment`): collected again - on the earliest date, or the charge date given -
  with a reason kept with the retry. GoCardless allows **up to 3 retries** of a payment and refuses one that has not
  failed ("Payment cannot be retried"). This moves money: workflows built on it should ask a person first.
- **Get a mandate** (`get_mandate`): its status (a retry needs it `active`), scheme and next possible charge date.
- **Get a customer** (`get_customer`): their name, company, email and address.
- **List events** (`list_events`): for one payment or mandate, of one kind and action (`resubmission_requested` counts
  a payment's retries), or since a time; up to 5,000.

## Triggers

- **An event** (`event`): each event GoCardless sends - all, or only the resource types (`payments`, `mandates` ...)
  and actions (`failed`, `confirmed`, `charged_back` ...) given - each a run of its own. GoCardless's webhooks are set
  up in its own pages: **Developers → Create → Webhook endpoint**, with the workflow's address and a secret of your own
  (the same one in this credential's webhook secret). Each delivery's `Webhook-Signature` (a SHA-256 HMAC of the body
  with that secret) is checked; one not signed so is refused, and one seen before is not run again.

## Not done

- Taking new payments, mandates and Billing Requests, cancelling, refunds, subscriptions, instalments, payouts and
  outbound payments - moving money other than a retry is left out on purpose.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a payment read (live and sandbox),
payments over two pages, a retry, a mandate, a customer, a payment's events, signed deliveries (filtered, and all), a
forged delivery refused, and a refusal in GoCardless's words.

```sh
openduct app check apps/gocardless --bar 80
openduct app test apps/gocardless
```
