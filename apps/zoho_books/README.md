# Zoho Books

[Zoho Books](https://www.zoho.com/books/): invoices listed, read, raised and marked as sent; a customer found by name
or email; a customer's payment recorded against its invoices; bills listed and read; and a payment to a vendor
recorded against its bills.

## Source

Written by hand from Zoho Books' API v3 reference, <https://www.zoho.com/books/api/v3/>, read on 2026-12-19:
Introduction (the API domain of each data center, `organization_id`, the call limits), OAuth, Errors, Pagination, and
the pages Invoices, Contacts, Customer Payments, Bills and Vendor Payments, each with the API description it offers
for download. Labels and descriptions are our own words.

## Signing in

**Sign in with Zoho**, one sign-in per data center: United States (`zoho_books`), Europe (`zoho_books_eu`), India
(`_in`), Australia (`_au`), Japan (`_jp`), Canada (`_ca`), Saudi Arabia (`_sa`) and China (`_cn`) - the one the Zoho
account is in. Whoever adds the credential registers a server-based client at <https://api-console.zoho.com> with the
callback address shown in the credential's form as its redirect URI, and types its client id and secret into the
credential. Signing in asks for `ZohoBooks.invoices.READ` and `.CREATE`, `contacts.READ`, `customerpayments.CREATE`,
`bills.READ`, `vendorpayments.CREATE` and `settings.READ`, and keeps the default organization's id; each action takes
another organization's id when given.

A credential connected before invoices and contacts were added has the narrower access it asked for then: connect
it again (Credentials, **Connect again**) so Zoho asks for the rest.

## Actions

- **List invoices** (`list_invoices`, the default): by `status` (`overdue`, `unpaid`, `sent`, `draft`...), customer,
  the customer's email, number, reference, or dates; each with its `total` and `balance` (what is still owed).
- **Get an invoice** (`get_invoice`): with its lines and `invoice_url`.
- **Create an invoice** (`create_invoice`): for a customer's contact id, with lines of `item_id` or `name`,
  `quantity` and `rate`. A draft, numbered by Zoho Books; `send` true e-mails it to the customer's contact persons.
- **Mark an invoice as sent** (`mark_invoice_sent`): no e-mail goes out.
- **Record a customer's payment** (`create_customer_payment`): `invoices` says what goes to each,
  `[{invoice_id, amount_applied}]`.
- **List contacts** (`list_contacts`): `contact_type` `customer` or `vendor`; `contact_name_contains` for part of a
  name, `email` for the main contact person's address.
- **List bills** (`list_bills`), **Get a bill** (`get_bill`) and **Record a payment to a vendor**
  (`create_vendor_payment`).

## Limits

- Lists are read 200 at a time, up to 10 pages (2,000 records).
- 100 requests a minute for each organization, and a daily number by plan; past either, 429, which is waited for
  and tried again up to three times.

## Not done

Invoices changed, voided, e-mailed or deleted; contacts added or changed; estimates, sales orders, credit notes,
expenses, items, bank accounts and reports; the United Arab Emirates data center (the reference names its API
domain but not where it signs in); and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (2026-12-19): `tests/`, with made-up data in the shapes of the reference's
examples - each action, invoices over two pages, and the Errors page's own refusal body (the page does not say
which HTTP status carries it; the recording uses 404). Two things the reference shows
differently from page to page, both read as shown: `page_context` is a record under Bills and Contacts and a list
of one record under Invoices; and a vendor payment's fields come beside `code` and `message`, not inside a wrapper,
while a customer payment's are inside `payment`.

```sh
openduct app check apps/zoho_books --bar 80
openduct app test apps/zoho_books
```
