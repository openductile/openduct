# InvoiceShelf

Your own InvoiceShelf (self-hosted invoicing): invoices and customers listed and created, and the items an invoice
can hold.

## Source

Written by hand from InvoiceShelf's API description (OpenAPI, "InvoiceShelf API" 3.0.0-alpha.2,
https://api-docs.invoiceshelf.com/openapi.json, read 2026-12-19). Labels and descriptions are our own words.

## Signing in

- **Address**: your installation's address with `/api/v1`, such as `https://invoices.example.com/api/v1`.
- **Access token**: a personal access token of your InvoiceShelf user (Laravel Sanctum). Sent as a bearer token.
- **Company**: the id of the company the calls are for. InvoiceShelf holds several companies, and every call here
  must carry one, in a `company` header.

## Actions

- **List invoices** (`list_invoices`, the default): each with its number, dates, status, amounts and customer. The
  description gives one parameter, `limit` (10 when empty), and no way to a next page or to filter, so none is sent.
- **Create an invoice** (`create_invoice`): `customer_id`, `invoice_number`, `invoice_date`, `items` (each a record
  of `name`, `quantity`, `price` and, if you like, `description`), `sub_total`, `tax`, `total` and `template_name`
  are all required by InvoiceShelf; `discount` and `discount_val` are too, and are sent as 0 when left empty.
  InvoiceShelf takes the amounts as given: work them out in the workflow.
- **List customers** (`list_customers`).
- **Create a customer** (`create_customer`): a name and, optionally, email, phone, contact, company, website,
  prefix, tax id, currency and a billing address (the country by its id).
- **List items** (`list_items`): what Check asks.

## Limits

- The description is of a pre-release (3.0.0-alpha.2), generated from the code: it types every field of an answer as
  text, which the outputs and the recordings follow. An installation of another version may differ.
- No paging or filters on the lists (none documented); estimates, payments, expenses, recurring invoices, sending an
  invoice and its PDF are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action and a refusal (401), with made-up data shaped as the description's
schemas (it carries no examples).

```sh
openduct app check apps/invoice_shelf --bar 80
openduct app test apps/invoice_shelf
```
