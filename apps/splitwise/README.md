# Splitwise

Shared bills in [Splitwise](https://www.splitwise.com): an expense added to a group and split equally between its
members, the group's balances and who owes whom, expenses listed, deleted and commented on.

## Source

Written by hand from Splitwise's API v3.0 reference and its OpenAPI description (<https://dev.splitwise.com/>, read
2026-12-04). Labels and descriptions are our own words.

## Signing in

Two ways:

- **Sign in with Splitwise** (OAuth 2.0): register an app once at <https://secure.splitwise.com/apps> with the
  callback address shown under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`) and enter its
  consumer key and secret there; each person then connects under **Credentials → Connect**.
- **Your app's API key**: on the same app page, **Generate API key** gives a key for your own Splitwise account only.

## Actions

- **Who I am** (`me`): your `id`, name and `default_currency`.
- **List groups** (`list_groups`) and **Get a group** (`get_group`): each group's `id`, `name`, `group_type`,
  `members` (`id`, `name`, `balance` by currency) and `debts` (Splitwise's simplified debts: `from`, `to`, `amount`,
  `currency_code`).
- **List friends** (`list_friends`): each friend's `id`, `name` and `balance`.
- **List expenses** (`list_expenses`): in a group or with a friend, between two dates if given, deleted ones left out;
  every page. Each has `id`, `description`, `cost`, `currency_code`, `date`, `category` and `shares` (`user_id`,
  `paid_share`, `owed_share`).
- **Add an expense split equally** (`create_expense`): an expense you paid, in a group, split equally between its
  members, with `currency_code`, `date`, `category_id` and `details` (notes). The cost is sent with two decimals.
- **Delete an expense** (`delete_expense`), **Comment on an expense** (`add_comment`).
- **List categories** (`list_categories`): the categories with their subcategories; an expense takes a subcategory's
  id.

Splitwise answers some refusals with 200 and a non-empty `errors`; they come back as refusals in Splitwise's words.

## Triggers

None: Splitwise has no webhooks. Read **List expenses** on a schedule with `dated_after` instead.

## Not done

- Expenses split by shares (unequal amounts, or with one friend outside a group), payments between friends, groups and
  friends created or changed, receipts uploaded, notifications.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - the user signed in with an API
key, groups with balances and debts, a group, friends, expenses over a month with a deleted one left out, a bill added
and split, one refused with 200 and errors, an expense deleted, a comment, categories, and a token withdrawn.

```sh
openduct app check apps/splitwise --bar 80
openduct app test apps/splitwise
```
