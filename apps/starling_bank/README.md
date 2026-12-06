# Starling Bank

[Starling Bank](https://www.starlingbank.com), the UK bank: accounts and balances, transactions (with the receipts
and invoices attached to them in the Starling app), and the note on a transaction. Personal and business accounts.

## Source

Written by hand from Starling's Public API description, <https://api.starlingbank.com/api/openapi.json> - the
reference the developer portal (<https://developer.starlingbank.com/docs>) shows - read on 2026-12-04: accounts,
balance, the transaction feed (changed since a time, and between two times), one feed item, its attachments (listed
and downloaded) and its user note. Labels and descriptions are our own words.

## Signing in

**A personal access token** (`starling_bank`): in Starling's developer portal, *Personal Access → Create Token*,
for one's own accounts, with the scopes the actions need (`account:read`, `balance:read`, `transaction:read`,
`attachment:read`, `transaction:edit` for notes). **A sandbox access token** (`starling_bank_sandbox`) reaches
api-sandbox.starlingbank.com.

## Actions

- **List accounts** (`list_accounts`): each account's id (`accountUid`) and its `defaultCategory` - the category the
  transaction actions and triggers take for the account's main balance.
- **Get an account's balance** (`get_balance`), in minor units (pence).
- **List transactions changed since a time** (`list_changed_transactions`) and **between two times**
  (`list_transactions`), and **Get a transaction** (`get_transaction`): amounts in minor units, `direction` IN or
  OUT, `status`, the counterparty, spending category, note, `hasAttachment` and `hasReceipt`.
- **List a transaction's attachments** (`list_attachments`) and **Download an attachment** (`download_attachment`,
  kept as a file).
- **Write a transaction's note** (`set_note`).

## Triggers

- **A new transaction** (`new_transaction`) and **A transaction new or changed** (`changed_transaction`): asked for
  every 5 minutes, over the three days before each poll. The first poll notes what is there and runs nothing.

Starling's API description has no webhook pages - webhooks are set up in its developer portal, whose pages need a
browser to read, so how they are signed could not be checked - and the triggers ask instead.

## Not done

Payments (they need a request signed with one's own key per call), savings spaces, standing orders, direct debits,
cards, statements and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, both triggers and a
refusal (the `{errors: [{message}], success: false}` shape of the reference).

```sh
openduct app check apps/starling_bank --bar 80
openduct app test apps/starling_bank
```
