# YNAB

[YNAB](https://www.ynab.com/): a plan's accounts, categories, payees and transactions listed, a plan read in full,
and a transaction added.

## Source

Written by hand from YNAB's API description, "YNAB API Endpoints" 1.95.0
(<https://api.ynab.com/papi/open_api_spec.yaml>), and its documentation page <https://api.ynab.com>, both read on
2026-12-19. Since v1.79 (2026-03-05) every path is under `/plans/{plan_id}` and answers say `plans` and `plan`; the
earlier `/budgets/{budget_id}` paths are no longer documented and are not used here. Labels and descriptions are our
own words.

## Signing in

**A personal access token**: in the YNAB web app, **Account Settings** > **Developer Settings** > **Personal Access
Tokens** > **New Token**. It is sent as a bearer token and is meant for the account's owner alone.

## Actions

- **List plans** (`list_plans`, the default): each plan's id and name.
- **Look up a plan** (`get_plan`): one plan in full. `plan_id` may be `last-used`, as in every action here
  (`default` only for a sign-in through an OAuth application with a default plan chosen, which this app has not).
- **List accounts** (`list_accounts`), **List categories** (`list_categories`: category groups, each with its
  categories) and **List payees** (`list_payees`).
- **List transactions** (`list_transactions`): from `since_date` (a year back when empty) to `until_date`, or only
  `uncategorized` or `unapproved` ones.
- **Add a transaction** (`create_transaction`): amounts are in milliunits (1,000 is one unit of the currency;
  -50000 is 50.00 paid out). A future date is refused. An `import_id` used before is refused (409), so a step tried
  again does not add it twice.

## Limits

- 200 requests an hour for each token, in a rolling window; then 429.
- No list is paged: each answers whole.

## Not done

Signing in through an OAuth application, months, scheduled transactions, changing or removing a transaction,
adding accounts, categories and payees, money movements, and delta requests (`last_knowledge_of_server`).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (2026-12-19): `tests/`, with made-up data in the shapes of the description's
schemas - each action and a refused token (YNAB's error shape `{error: {id, name, detail}}` and its `not_authorized`; the detail's
words are made up).

```sh
openduct app check apps/ynab --bar 80
openduct app test apps/ynab
```
