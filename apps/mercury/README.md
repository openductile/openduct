# Mercury

A [Mercury](https://mercury.com) business bank account, read only: the organisation's accounts with their balances,
and their transactions - by account, between two days, by kind of spending - such as a weekly line of the balance and
the week's spending by category in a sheet.

## Source

Written by hand from Mercury's API reference, read on 2026-12-04: Get all accounts, List account transactions, List
transactions and Get transaction by ID (<https://docs.mercury.com/reference>), and Getting Started
(<https://docs.mercury.com/docs/getting-started>: the bearer token, with its `secret-token:` prefix, and read-only
tokens). Labels and descriptions are our own words. Mercury's reference shows no shape for its refusals: a refused
request fails the step with Mercury's status and answer as they came.

## Signing in

**A read-only API token**: in Mercury, **Settings → Tokens → Create an API Token**, of the type **Read Only** (it needs
no list of allowed IP addresses). Paste it whole, `secret-token:` included. This app only reads: nothing it does can
move money.

## Actions

- **List accounts** (`list_accounts`, the default): each with its name, kind, status, and current and available
  balance.
- **List an account's transactions** (`list_account_transactions`): one account's, newest first - between two days
  (the last 30 by default), of one status or kind of spending (`mercuryCategory`, as `Software`), or matching a word;
  up to 10,000. Spending is negative, money in positive.
- **List transactions of every account** (`list_transactions`): one page of up to 1,000, newest first - Mercury's
  reference does not say how its next-page cursor is used, so narrow the days for more.
- **Get a transaction** (`get_transaction`).

## Triggers

None: Mercury's webhooks are not read here; a schedule with **List an account's transactions** gives the same news.

## Not done

- Sending money, transfers, recipients, approval requests, cards, invoices, statements, treasury and credit
  accounts - anything that moves money is left out on purpose.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - accounts listed, an account's
transactions over two pages, every account's transactions, a transaction read, and a refusal.

```sh
openduct app check apps/mercury --bar 80
openduct app test apps/mercury
```
