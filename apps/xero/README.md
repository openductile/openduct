# Xero

Contacts and invoices in [Xero](https://www.xero.com).

## Your app at Xero (made by whoever adds the credential)

1. At [developer.xero.com](https://developer.xero.com/app/manage), **New app**: a **Web app**, with the redirect URI
   shown in the credential's form in OpenDuct (`https://<your studio>/oauth/callback`).
2. Generate a client secret, and copy the **Client id** and **Client secret**: the credential's form asks for them.

## Connecting an organisation

Under Credentials, add a Xero credential and **Connect**: sign in at Xero and allow the organisation. OpenDuct keeps
the token and the organisation's id, and renews the token as it runs out.

## Actions

- **Add a contact** (`add_contact`).
- **Find contacts** (`find_contacts`): those whose name, first or last name, contact number or email holds some words.
  Tested with recorded exchanges only (added 2026-12-04).
- **Make an invoice** (`create_invoice`): its lines in Xero's own form; a draft unless you say AUTHORISED; optionally
  its date, a reference and its currency (these three tested with recorded exchanges only, added 2026-12-04).
- **Make a bill** (`create_bill`): a supplier's bill to pay (`ACCPAY`) - the supplier's invoice number, its date and due
  date, lines in Xero's form, whether amounts include tax, its currency and a link to the scan; a draft unless you say
  SUBMITTED or AUTHORISED. Tested with recorded exchanges only (added 2026-12-04).
- **List invoices** (`list_invoices`): optionally only some statuses, only sales invoices or only bills, and only
  those dated between two days; every page. The type and dates tested with recorded exchanges only (added 2026-12-04).
- **List credit notes** (`list_credit_notes`): to customers and from suppliers, optionally dated between two days;
  every page. Tested with recorded exchanges only (added 2026-12-04).
- **List contact groups** (`list_contact_groups`) and **Look up a contact group** (`get_contact_group`): a group's
  contacts, by id and name - such as the customers an account manager looks after. Tested with recorded exchanges only
  (added 2026-12-03).
- **List bank transactions** (`list_bank_transactions`): money received (or spent) since a day, in one bank account
  if given; every page. Bank statement lines not yet reconciled are not among them (Xero's API does not give them).
- **Record a payment against an invoice** (`add_payment`): into a bank account by its code; tested with a recorded
  exchange only (added 2026-12-03).
- **Attach a file to an invoice or a bill** (`attach_file`): a run's file - a supplier's e-invoice, its PDF - under
  the name given, letters, digits, `.`, `_` and `-` kept and anything else made `-`. Needs a credential connected with
  **Sign in with Xero, to attach files too**, which asks Xero for `accounting.attachments` beside the usual access; a
  credential connected the first way is refused by Xero for it until it is connected again that way (**Access**, then
  **Connect again**, keeps its name). Tested with a recorded exchange only (added 2026-12-13).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges from Xero's documented requests and answers (`tests/`).

List invoices' recorded answer was made fuller on 2026-11-28 from Xero's API description
(<https://github.com/XeroAPI/Xero-OpenAPI/blob/master/xero_accounting.yaml>, version 20.1.0, read that day): each
invoice with its status, dates, amounts and contact. Xero's own example of the list shows a contact's id and name;
its email is in its examples of one invoice, so whether the list gives it is not confirmed.
