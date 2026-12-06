# PaintScout

Painting estimates in [PaintScout](https://www.paintscout.com): quotes with their totals and line items, contacts, and
PaintScout's events (a quote accepted, sent, viewed or declined, an invoice made, a payment received) as they happen.

## Source

Written by hand from PaintScout's API reference, <https://help.paintscout.com/developers/>, and its OpenAPI
description, <https://openapi.paintscout.com/v2/openapi.yml>, read on 2026-12-04: an API key as a bearer token,
`GET /quotes` (a Lucene-style `query`, `sort`, `page`, `perPage`), `/quotes/{id}`, `/quotes/{id}/items`,
`GET /contacts` and `/contacts/{id}`, `GET /webhook-events/{id}`, `POST /webhooks` and `DELETE /webhooks/{id}`, the
delivery signature, and the `{errors: [...]}` refusal. Labels and descriptions are our own words.

## Signing in

**An API key**: in PaintScout, **Account Settings** → **API Keys** → **Create New API Key**. The API is an
account-level beta: when **API Keys** is missing, PaintScout's support turns it on. (PaintScout's OAuth sign-in is for
approved partners only.)

## Actions

- **List quotes** (`list_quotes`): by PaintScout's filter (`status:accepted AND dates.accepted:[2026-12-01 TO *]`,
  `quoteType.label:Exterior`, ...), each with `contact`, `jobAddress`, `status`, `dates` (epoch milliseconds) and
  `totals` (`price`, `laborPrice`, `materialsPrice`, `afterDiscount`, `afterTax`, `hours`); up to 1,000.
- **Get a quote** (`get_quote`): one quote, with its billing contact, tax, discount, notes and customer links.
- **List a quote's line items** (`list_quote_items`): by section - `bid` (what was quoted), `options`,
  `additionalWork`, `pending`, `archived` - each with `name`, `description`, `hours`, `quantity` and `price`.
- **Find contacts** (`find_contacts`) and **Get a contact** (`get_contact`): name, company, email, phone and address.
- **Get an event** (`get_event`): an event PaintScout sent, by the id each delivery carries: its kind (`event`) and
  the record it is about (`documentType`, `documentId`, such as a quote's id).

## Triggers

- **An event** (`event`): each event of the kinds the workflow lists (`quote-accepted` unless it names others, such as
  `quote-sent`, `invoice-created`, `payment-received`, `contact-created`), optionally only for some quote types.
  Turning the workflow on adds a webhook for its address (`POST /webhooks`) with a token of its own; PaintScout signs
  each delivery with it (`X-PaintScout-Signature`, `v1=` over the time and the body), and a delivery not signed with
  it, or signed more than five minutes before, is refused. Turning the workflow off deletes the webhook. The run's
  value is `{event_id, delivery}`: PaintScout documents only the body of its test send, so read the record with
  **Get an event** (`documentId`) and then **Get a quote**. PaintScout's test sends (`ping`) run nothing.

## Not done

- Creating and changing quotes, invoices, deals, calendar events, tasks, files, notes and the settings lists.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - accepted quotes over two pages, a
quote and its line items, a contact found and read, an event read back, a missing quote refused in PaintScout's words,
and the event trigger registered, taken away, run, passed over (a test send) and refused (another secret, and too old).

```sh
openduct app check apps/paintscout --bar 80
openduct app test apps/paintscout
```
