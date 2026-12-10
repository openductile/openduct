# FreeAgent

[FreeAgent](https://www.freeagent.com), the accounting app for small businesses and freelancers: VAT returns and when
they are due, bank accounts and their transactions (added, explained, with a receipt attached), invoices and contacts.

## Source

Written by hand from FreeAgent's API reference, <https://dev.freeagent.com/docs>, read on 2026-12-04: OAuth, the
introduction (JSON, a User-Agent, pages of up to 100 with the Link header), VAT Returns, Bank Accounts, Bank
Transactions (list and the JSON statement upload), Bank Transaction Explanations, Bank Transaction Explanation
Attachments (with `X-Api-Version: 2026-09-01`, FreeAgent's default since 1 December 2026), Invoices and Contacts.
Labels and descriptions are our own words.

## Signing in

**Sign in with FreeAgent** (`freeagent`), or a **sandbox account** (`freeagent_sandbox`, api.sandbox.freeagent.com).
Whoever adds the credential registers an app at <https://dev.freeagent.com> (Create New App), with the callback
address shown in the credential's form as its OAuth redirect URI, and types its OAuth identifier and secret into the
credential. FreeAgent has no scopes: the app reaches what the person who signs in may (VAT returns need the Tax,
Accounting & Users access level, bank accounts Banking).

## Actions

- **List VAT returns** (`list_vat_returns`) and **Get a VAT return** (`get_vat_return`, by the last day of its
  period): when each is due, its filing status (`unfiled`, `pending`, `rejected`, `filed`, `marked_as_filed`), the
  payments due, and one return's boxes.
- **List bank accounts** (`list_bank_accounts`).
- **List bank transactions** (`list_bank_transactions`): between dates, changed since a time, or only those
  `unexplained`, `explained` or `marked_for_review`; up to 1,000.
- **Add bank transactions** (`upload_statement`): a statement of transactions (`dated_on`, `amount`, `description`,
  `fitid`); FreeAgent leaves out ones it already has with the same date, amount and description.
- **Explain a bank transaction** (`explain_bank_transaction`): what it was, its category and VAT rate - or, given a
  bank account instead, the transaction added with its explanation.
- **Attach a receipt to an explanation** (`add_explanation_attachment`): a photo or PDF, as Base64 (an
  `extract_file` step's `base64` of a file an earlier step gave).
- **List invoices** (`list_invoices`), **Get an invoice** (`get_invoice`) and **Create an invoice**
  (`create_invoice`, as a draft).
- **List contacts** (`list_contacts`) and **Add a contact** (`create_contact`).

## Not done

Filing VAT returns and marking them filed or paid, bills, expenses, projects, timeslips, estimates, sending invoices
by email, the categories list, and file statement uploads (multipart).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action and a refusal.
FreeAgent's pages show no error body: the refusal recorded is in the `{errors: [{message}]}` shape it answers with.

```sh
openduct app check apps/freeagent --bar 80
openduct app test apps/freeagent
```
