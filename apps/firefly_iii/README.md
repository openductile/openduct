# Firefly III

Your own [Firefly III](https://www.firefly-iii.org), the personal finance manager you run yourself: expenses, income
and transfers recorded and searched, and the accounts they move between.

## Source

Written by hand from Firefly III's own API description, `dist/firefly-iii-v6.7.8-v1.yaml` of
<https://github.com/firefly-iii/api-docs> (OpenAPI 3.0, read 2026-12-04), and its API how-to (the
`features/api.md` page of <https://github.com/firefly-iii/docs>) for the token and the `Accept: application/json`
header it needs. Firefly III's search keywords are from its `config/search.php`. The vendor's API reference:
<https://api-docs.firefly-iii.org/>. Labels and descriptions are our own words.

## Signing in

Firefly III runs on your own server: the credential gives its address (`https://firefly.example.com`), and the app
reaches only that. **A personal access token**: in Firefly III, **Options → Profile → OAuth → Personal Access
Tokens → Create new token**. It is sent as `Authorization: Bearer ...`.

## Actions

- **Record a transaction** (`create_transaction`): a withdrawal (an expense), a deposit (income) or a transfer - its
  amount, date, description, the accounts it moves between (by name or id; an expense account named for a new
  supplier is made), currency, category, budget, tags, notes, an id and a link from another system, the invoice and
  due dates. With `refuse_duplicate`, one identical to a transaction already there is refused; Firefly III's rules
  run on it unless `skip_rules`.
- **Change a transaction** (`update_transaction`): its category (by name, made if new), budget, tags, notes or
  description; a split by its `journal_id` (`transaction_journal_id`, needed when it has several). Firefly III's
  rules do not run on the change unless `apply_rules`.
- **Find transactions** (`search_transactions`): Firefly III's search - words, or its keywords such as
  `external_id_is:paperless-412` - every page, up to 500.
- **List accounts** (`list_accounts`): of one kind if given (`asset`, `expense`, `revenue`, `liabilities`, ...),
  with their balances, every page.

## Not done

- Attachments (a file is sent to Firefly III in a second request of its own), budgets, bills, piggy banks, rules
  and recurring transactions; deleting a transaction.
- Signing in with OAuth at your Firefly III: a personal access token is simpler for an installation of your own.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a transaction recorded, one's
category changed, a duplicate refused, a search over two pages, the accounts listed.

```sh
openduct app check apps/firefly_iii --bar 80
openduct app test apps/firefly_iii
```
