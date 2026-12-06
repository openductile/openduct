# Lago

Customers, plans, subscriptions, usage and invoices in [Lago](https://getlago.com), for billing by what is used.

## Signing in

- **An API key** (`lago`): from the developer pages of Lago. It is sent as `Authorization: Bearer <key>`, to
  Lago's US service (`api.getlago.com`) - or, with an address given (`https://lago.example.com/api/v1`), to a Lago
  of your own.
- **An API key (Lago's EU service)** (`lago_eu`): the same, sent to `api.eu.getlago.com`.

The **event** trigger also needs the organization's **HMAC key**, which Lago signs its webhooks with: put it in
the credential.

Customers, subscriptions and plans go by your own ids and codes (`external_id`, `code`); invoices, wallets and
payments by Lago's (`lago_id`).

## Actions

- **Find customers** (`list_customers`): Customers, all of them or those matching some words.
- **Look up a customer** (`get_customer`): One customer, by its id in your own system.
- **Create or update a customer** (`upsert_customer`): Adds a customer, or changes the one that has the id already.
- **Get a customer's portal link** (`get_portal_url`): A link that signs the customer in to their portal, where they see their invoices and usage.
- **Get a customer's usage so far** (`get_current_usage`): What a customer has used in the current billing period of a subscription, and what it comes to.
- **Find subscriptions** (`list_subscriptions`): Subscriptions, all of them or those of a customer or a plan.
- **Look up a subscription** (`get_subscription`): One subscription, by its id in your own system.
- **Assign a plan to a customer** (`create_subscription`): Subscribes a customer to a plan; with the id of a subscription that is there, moves it to another plan.
- **Update a subscription** (`update_subscription`): Changes a subscription's name or its dates.
- **Terminate a subscription** (`terminate_subscription`): Ends a subscription now.
- **Send a usage event** (`send_usage`): Tells Lago that a customer used something - one event of a billable metric - to be billed for it.
- **Look up a usage event** (`get_event`): One usage event, by the id it was sent with.
- **Find invoices** (`list_invoices`): Invoices, all of them or those of a customer, a status, a payment status or a period.
- **Look up an invoice** (`get_invoice`): One invoice with its fees, by its id in Lago.
- **Get an invoice as a PDF** (`download_invoice`): The invoice with a link to its PDF (file_url); Lago may still be making the file the first time.
- **Finalize a draft invoice** (`finalize_invoice`): Makes a draft invoice final, so it is issued and can be paid.
- **Void an invoice** (`void_invoice`): Marks a final invoice as void; it is no longer owed.
- **Retry an invoice's payment** (`retry_invoice_payment`): Asks the payment provider once more to collect an invoice whose payment failed.
- **Find payments** (`list_payments`): Payments, all of them or those of a customer or an invoice.
- **List plans** (`list_plans`): The plans customers can be subscribed to.
- **Look up a plan** (`get_plan`): One plan with its charges, by its code.
- **List billable metrics** (`list_billable_metrics`): The things usage is measured by - what a usage event's code names.
- **Find wallets** (`list_wallets`): Wallets of prepaid credits, all of them or a customer's.
- **Create a wallet** (`create_wallet`): Gives a customer a wallet of prepaid credits, bought or granted.
- **Apply a coupon to a customer** (`apply_coupon`): Gives a customer a coupon's discount on their next invoices.

## Triggers

- **An event Lago sends** (`event`): each event of the kinds chosen (`events`, with commas, such as
  `invoice.created, invoice.payment_failure`; `*` for all). Turning the workflow on adds a webhook endpoint for its
  address that signs with `hmac`; each delivery's `X-Lago-Signature` (the Base64 of the HMAC-SHA256 of the body,
  with the organization's HMAC key) is checked, and one whose `X-Lago-Unique-Key` was seen is not run twice.
  Turning it off deletes the endpoint.
- **A new invoice** (`new_invoice`): each invoice made, optionally of one status, asked for every 5 minutes; for
  when the HMAC key is not at hand.

## Source

Facts (hosts, paths, fields, sign-in, how webhooks are signed) from Lago's own API description:
<https://github.com/getlago/lago-openapi/blob/73ecc61c68c56c2b98acdc8a9af1e30bca425f21/openapi.yaml> (AGPL-3.0;
fetched 2026-11-28; its texts are not copied: the labels and descriptions here are our own words), and
<https://getlago.com/docs/api-reference/webhooks/format---signature> (2026-11-28) for which key signs. The app was
started with `openduct app from-openapi` and finished by hand.

## Not done

- Lago's other two ways of signing webhooks: `jwt` (its default, RS256 with Lago's public key) and
  `standard_webhooks` (signed over the message's id, its time and the body, with a key of the endpoint's own) are
  kinds of signature OpenDuct's triggers do not check yet. The endpoint this app adds asks for `hmac`.
- Usage sent many events at a time, plans' and billable metrics' making, one-off invoices, credit notes, coupons'
  making, wallet top-ups, taxes and the other ~200 operations of the API (a custom app made from the same
  description can add them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description's schemas, with made-up values; the refusals, the EU
service, a server of your own, the pages and the triggers written by hand, the signed delivery signed as Lago documents
with a tool of our own.

```sh
openduct app check apps/lago --bar 80
openduct app test apps/lago
```
