# ERPNext

Items, stock, customers, sales orders, invoices and payments - any record of an [ERPNext](https://erpnext.com) site,
on Frappe Cloud or your own server, through the Frappe Framework's REST API.

## Source

Written by hand from the Frappe Framework's REST API reference, <https://docs.frappe.io/framework/user/en/api/rest>
(read 2026-12-04), and the code it describes (frappe/frappe `version-15`: `frappe/api/v1.py`,
`frappe/model/document.py`, `frappe/utils/response.py`, MIT), with two ERPNext methods (frappe/erpnext `version-15`:
`erpnext.stock.utils.scan_barcode` and
`erpnext.accounts.doctype.payment_entry.payment_entry.get_payment_entry`, GPL-3.0). The labels and descriptions are
our own words.

## Signing in

**An API key and secret** (`erpnext`): in ERPNext, open your user (or, better, a user made for the workflows with
only the roles they need) → **Settings** → **API Access** → **Generate Keys**. The API secret is shown once. Give the
site's address (`https://erp.example.com`, or `https://mycompany.frappe.cloud`), the key and the secret; they are
sent as `Authorization: token <key>:<secret>`. Everything the user's roles may not see or do, the API may not either.

## Actions

Every kind of record is named by its DocType - `Customer`, `Item`, `Sales Order`, `Sales Invoice`, `Stock Entry`,
`Payment Entry`, and so on - and each record by its name (`ACC-SINV-2026-00041`).

- **Find records** (`find_records`): those a list of filters holds for (`[["status", "=", "Overdue"]]`; Frappe's
  operators `=`, `!=`, `>`, `<`, `>=`, `<=`, `like`, `in`, `not in`, `between`, `is`), with the fields named, in an
  order; every page (up to 2,000 records).
- **Look up a record** (`get_record`): one record with its tables of lines.
- **Add a record** (`create_record`, the default): its fields as a record, its lines as lists of records. With
  `submit: true` it is submitted in the same request (`docstatus` 1) - a stock entry moves stock, an invoice or a
  payment is booked - or not saved at all when ERPNext refuses it.
- **Change a record** (`update_record`): the fields given; `submit: true` submits a draft.
- **Find an item by a barcode** (`scan_barcode`): the item of an item's barcode, a serial number or a batch, with
  its unit, as ERPNext's own scanner finds it; an empty record when the code is no item's.
- **Draft a payment for an invoice** (`draft_payment`): the payment entry ERPNext works out for an invoice or order -
  party, accounts, the outstanding amount or the amount given - not yet saved; Add a record books it.

## Triggers

- **A new record** (`new_record`): each record of a kind added, newest first, asked every 5 minutes.

## Not done

- ERPNext's own webhooks (**Webhook** records, which post a document to an address on an event): a workflow's
  webhook trigger can take them, but no trigger here registers one or checks their signature.
- Deleting, cancelling and amending records, files, reports, and other whitelisted methods.
- Sign-in with a user name and password (a session cookie) or OAuth.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the reference and the code
above, with made-up data.

```sh
openduct app check apps/erpnext --bar 80
openduct app test apps/erpnext
```
