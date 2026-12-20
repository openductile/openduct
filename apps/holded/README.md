# Holded

[Holded](https://www.holded.com/): sales invoices listed, read and raised; contacts found by name, email or tax
number; and the product catalogue listed.

## Source

Written by hand from Holded's API reference, <https://www.holded.com/en-us/developers/api-reference>, read on
2026-12-19: Authentication, Error handling, Pagination, API limits, and the reference pages List invoices, Get an
invoice, Create an invoice, List contacts, Search contacts by name, Get a contact by ID and List all products. Every
address is `https://api.holded.com/api/v2/...` and every field snake_case. Labels and descriptions are our own words.

## Signing in

**An API key**: in Holded, **Settings** > **Developers** > **Credentials** > **Add API Token**. It is shown once and
sent as `Authorization: Bearer`. A key has scoped permissions; the actions here need `sales:invoices.read`,
`sales:invoices.write`, `contacts:contacts.read` and `inventory:products.read`. A key without one is refused (403).

## Actions

- **List invoices** (`list_invoices`, the default): all, one contact's, by payment status (`overdue` is unpaid or
  part paid and past due), by approval (`draft`, `approved`), by issue or due date. Amounts are decimal text
  (`"121.00"`); `payments_pending` is what is still owed.
- **Get an invoice** (`get_invoice`): with its lines and `payments_detail`.
- **Create an invoice** (`create_invoice`): for an existing contact, each line with `name`, `units`, `price` and
  `taxes` (tax keys such as `s_iva_21`). Gives the new `id` only. Leave the number to a numbering series
  (`number_line_id`): Holded warns against a number of one's own in a series' format.
- **List contacts** (`list_contacts`): filters match exactly (`email`, `phone`, `mobile`, `code`, `custom_id`,
  `type`). **Find contacts by name** (`search_contacts`): by how the name begins. **Get a contact** (`get_contact`).
- **List products** (`list_products`): all, or by name.

## Limits

- Lists come 200 a page (the most each list's page allows), followed by cursor up to 10 pages: 2,000 records.
- Requests a minute and calls a month go by plan (Starter 60 a minute and 500 a month, up to Premium 600 and
  100,000); past either, 429 with `Retry-After`, which is waited for up to a minute, three times.
- A plan's yearly invoice limit refuses a new invoice with 402.

## Not done

Changing, approving, sending, paying and deleting invoices, purchases and other documents, adding and changing
contacts and products, stock, accounting, banking, CRM, projects, team, and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (2026-12-19): `tests/`, with made-up data in the shapes of the reference's
examples - each action, invoices over two cursor pages, and the reference's own not-found refusal.

```sh
openduct app check apps/holded --bar 80
openduct app test apps/holded
```
