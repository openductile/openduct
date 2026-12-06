# Invoice Ninja

Clients, invoices, quotes, payments, products and tasks in [Invoice Ninja](https://invoiceninja.com) (version 5), hosted or on your own server.

## Signing in

**An API token** (`invoice_ninja`): in Invoice Ninja, **Settings → Account Management → Integrations → API
tokens**, add a token. It is sent in the `X-API-TOKEN` header. For an Invoice Ninja on your own server, give its
address too (`https://invoices.example.com`); left empty, the hosted `invoicing.co` is asked.

Ids are the short texts Invoice Ninja gives (`Opnel5aKBz`), not numbers.

## Actions

- **Find clients** (`list_clients`): Clients, all of them or those matching a name, an email or some words.
- **Look up a client** (`get_client`): One client with its contacts, by its id.
- **Create a client** (`create_client`): Adds a client with a first contact.
- **Update a client** (`update_client`): Changes a client's details; Invoice Ninja wants its contacts sent again.
- **Find invoices** (`list_invoices`): Invoices, all of them or those of a client, a number, a payment status or matching some words.
- **Look up an invoice** (`get_invoice`): One invoice with its lines, by its id.
- **Create an invoice** (`create_invoice`): Makes a draft invoice for a client; Send, mark or archive invoices sends it.
- **Update an invoice** (`update_invoice`): Changes an invoice's dates, notes or lines.
- **Send, mark or archive invoices** (`invoice_action`): Does one thing to one or more invoices - emails them, marks them sent or paid, archives, restores, cancels or deletes them.
- **Find payments** (`list_payments`): Payments, all of them or those of a client, a number or matching some words.
- **Look up a payment** (`get_payment`): One payment, by its id.
- **Record a payment** (`create_payment`): Records money received from a client, against invoices when given.
- **Find products** (`list_products`): Products, all of them or those of a product key or matching some words.
- **Create a product** (`create_product`): Adds a product or service to put on invoices and quotes.
- **Update a product** (`update_product`): Changes a product's name, description, prices or tax.
- **Find quotes** (`list_quotes`): Quotes, all of them or those of a client, a number or matching some words.
- **Look up a quote** (`get_quote`): One quote with its lines, by its id.
- **Create a quote** (`create_quote`): Makes a draft quote for a client; Send, approve or convert quotes sends it.
- **Send, approve or convert quotes** (`quote_action`): Does one thing to one or more quotes - emails them, marks them sent, approves them, converts them to invoices, archives, restores or deletes them.
- **List vendors** (`list_vendors`): The vendors (suppliers) of the company.
- **Create a vendor** (`create_vendor`): Adds a vendor (a supplier).
- **List projects** (`list_projects`): The projects of the company.
- **List tasks** (`list_tasks`): The tasks (time worked) of the company.
- **Create a task** (`create_task`): Adds a task - work done for a client or a project, with its time when given.
- **Find recurring invoices** (`list_recurring_invoices`): Invoices sent again and again, all of them or those of a client or matching some words.

## Triggers

- **A new invoice** (`new_invoice`): each invoice made, optionally one client's, asked for every 5 minutes (or as
  the workflow says).
- **A new payment** (`new_payment`): each payment recorded or received.
- **A new client** (`new_client`): each client added.

## Source

Facts (paths, fields, sign-in) from Invoice Ninja's own API description:
<https://github.com/invoiceninja/invoiceninja/blob/15ea35ea63f367eba33c04b7acd9ab1227853537/openapi/api-docs.yaml>
(fetched 2026-11-28; Invoice Ninja is under the Elastic License 2.0, which is not an open licence for its texts, so
the labels and descriptions here are our own words), and the API reference at <https://api-docs.invoicing.co/>.
The app was started with `openduct app from-openapi` and finished by hand.

## Not done

- Invoice Ninja's webhooks: the description says too little of them (no fields for adding one, nothing of how a
  delivery is told to be genuine) to write a trigger that checks them. The triggers here ask for the newest records
  instead.
- One record's answer is read whether or not it is wrapped in `data` (the description shows it bare).
- Changing an invoice: the description gives it no fields; this app sends an invoice's fields as creating one does.
- An invoice or quote takes its lines as a list of records. A new client takes one contact; changing a client
  takes all its contacts as a list, as Invoice Ninja wants them sent again.
- Expenses (the description gives adding one no fields), credits, purchase orders, recurring invoices' making,
  bank transactions, reports and the other ~350 operations of the API (a custom app made from the same description
  can add them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description's schemas, with made-up values; the refusal, a server of
your own, a client's contact and the triggers' polls written by hand from the description.

```sh
openduct app check apps/invoice_ninja --bar 80
openduct app test apps/invoice_ninja
```
