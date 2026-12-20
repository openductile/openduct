# Pennylane

Customers, invoices, suppliers, products and bank transactions in [Pennylane](https://www.pennylane.com), the accounting and finance platform.

## Signing in

- **A company API token** (`pennylane`): in Pennylane, **Settings → Connectivity → Developers**, add a token with
  the scopes your workflows need (reading only, or writing too, for customer invoices, customers, suppliers,
  products ...). It is sent as `Authorization: Bearer <token>`.
- **Sign in with Pennylane** (`pennylane_oauth`): a person signs in at Pennylane. Whoever adds the credential
  registers an OAuth application with Pennylane, gives it the callback address shown in the credential's form
  (`https://<your studio>/oauth/callback`), and types the client id and secret into the credential.

Conditions for a search are JSON text, each with a field, an operator (`eq`, `not_eq`, `lt`, `lteq`, `gt`, `gteq`,
`in`, `not_in`) and a value: `[{"field":"date","operator":"gteq","value":"2026-01-01"}]`. Which fields each list
takes is in Pennylane's API reference.

## Actions

- **Who I am** (`get_me`): The user and the company the credential belongs to; a quick check that it works.
- **Find customers** (`list_customers`): Customers, companies and people, all of them or those that meet conditions.
- **Look up a customer** (`get_customer`): One customer, by its id.
- **Create a customer (a company)** (`create_company_customer`): Adds a customer that is a company, with its billing address.
- **Create a customer (a person)** (`create_individual_customer`): Adds a customer that is a person, with their billing address.
- **Find customer invoices** (`list_customer_invoices`): Invoices and credit notes made out to customers, all of them or those that meet conditions.
- **Look up a customer invoice** (`get_customer_invoice`): One customer invoice, by its id.
- **Create a customer invoice** (`create_customer_invoice`): Makes an invoice for a customer, as a draft or final at once.
- **Finalize a draft invoice** (`finalize_customer_invoice`): Makes a draft invoice final; it gets its number and can no longer be changed.
- **Send a customer invoice by email** (`send_customer_invoice`): Emails a final invoice to the customer, or to the addresses given.
- **Mark a customer invoice as paid** (`mark_customer_invoice_paid`): Marks an invoice as paid.
- **Find suppliers** (`list_suppliers`): Suppliers, all of them or those that meet conditions.
- **Look up a supplier** (`get_supplier`): One supplier, by its id.
- **Create a supplier** (`create_supplier`): Adds a supplier.
- **Find supplier invoices** (`list_supplier_invoices`): Invoices received from suppliers, all of them or those that meet conditions.
- **Look up a supplier invoice** (`get_supplier_invoice`): One supplier invoice, by its id.
- **Import a supplier e-invoice** (`import_supplier_e_invoice`): a Factur-X PDF, or UBL or CII XML, read by Pennylane
  into a supplier invoice; gives its id and address. Needs the scope `supplier_invoices:all`. Written from the API
  description's `createSupplierInvoiceEInvoiceImport` (Company V2, version 2.0, read 2026-12-13); its options -
  the supplier and the ledger account of each line - are not sent, so Pennylane chooses them. Tested with a recorded
  exchange only.
- **Find products** (`list_products`): Products and services put on invoices, all of them or those that meet conditions.
- **Look up a product** (`get_product`): One product, by its id.
- **Create a product** (`create_product`): Adds a product or service to put on invoices.
- **Update a product** (`update_product`): Changes a product's name, description, price or VAT rate.
- **Find quotes** (`list_quotes`): Quotes made for customers, all of them or those that meet conditions.
- **Look up a quote** (`get_quote`): One quote, by its id.
- **Find bank transactions** (`list_transactions`): The money in and out of the company's bank accounts, all of it or what meets conditions.
- **List bank accounts** (`list_bank_accounts`): The company's bank accounts.
- **List categories** (`list_categories`): The analytical categories invoices and transactions are sorted into.

## Triggers

- **A new customer invoice** (`new_customer_invoice`): each invoice or credit note made out to a customer, asked
  for every 5 minutes (or as the workflow says).
- **A new supplier invoice** (`new_supplier_invoice`): each invoice received from a supplier.
- **A new customer** (`new_customer`): each customer added.

## Source

Facts (hosts, paths, fields, sign-ins) from Pennylane's own description of its Company API v2:
<https://pennylane.readme.io/openapi/accounting.json> (version 2.0, fetched 2026-11-28; it states no licence, so
the labels and descriptions here are our own words), and Pennylane's guides on tokens and filters
(<https://pennylane.readme.io/docs/generating-my-api-token>, <https://pennylane.readme.io/docs/setting-up-filters>,
2026-11-28). The app was started with `openduct app from-openapi` and finished by hand.

## Not done

- Pennylane's webhooks: they tell of few things so far (e-invoicing statuses, files), and how a delivery is
  signed was not found in the description; the triggers here ask for the newest records instead.
- The Firm API (for accounting firms, across their clients' companies).
- An invoice takes its lines as a list of records; sections, discounts, installments and e-invoicing fields are
  not offered. A customer takes a billing address; a delivery address and payment conditions are not offered.
- Ledger entries and accounts, journals, quotes' making, file attachments, mandates, subscriptions, exports and
  the other ~130 operations of the API (a custom app made from the same description can add them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description's schemas, with made-up values; the refusal, a search over
two pages, the sign-in at Pennylane and the triggers' polls written by hand from the description.

```sh
openduct app check apps/pennylane --bar 80
openduct app test apps/pennylane
```
