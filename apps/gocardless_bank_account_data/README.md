# GoCardless Bank Account Data

Open banking through [GoCardless Bank Account Data](https://gocardless.com/bank-account-data/) (once Nordigen): a
bank linked, then its accounts' details, balances and transactions read.

## Source

Written by hand from the API's own description ("GoCardless Bank Account Data API", 2.0 (v2)) at
<https://bankaccountdata.gocardless.com/api/v2/swagger.json> and the documentation at
<https://docs.gocardless.com/docs/bank-account-data>, read on 2026-12-19. Labels and descriptions are our own
words.

## Signing in

A **secret id** and **secret key** from the Bank Account Data portal, under User secrets. They are traded for an
access token (a day long, by default) whenever one is needed, and the token is sent as `Authorization: Bearer ...`.

## Actions

- **List banks in a country** (`list_institutions`): each bank's id, name and how many days of transactions it
  gives. What Check asks, and the default action.
- **Start a bank connection** (`create_requisition`): `institution_id` and `redirect` are required. It gives a
  `link`: the person follows it, signs in at their bank and approves, and is sent on to `redirect`.
- **Look up a bank connection** (`get_requisition`): its `status` (`LN` once linked) and `accounts`, the ids the
  other actions take.
- **Get account details** (`get_account_details`), **Get account balances** (`get_account_balances`) and **Get
  account transactions** (`get_account_transactions`, `{booked, pending}`, between two dates if you say): as the
  bank gives them, in the Berlin Group's format.

## Limits

- A workflow cannot sign in at the bank for the person: the link has to be followed by them.
- A `reference` must be new each time; GoCardless refuses one it has seen.
- End-user agreements, deleting a connection, an account's metadata and the premium products are not done.
- A read GoCardless limits is answered 429 with how long to wait, in its own words.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action, made with a token already in hand, and a refusal (400,
the description's own example of an account id that is not one), with made-up data shaped as the description's
schemas.

```sh
openduct app check apps/gocardless_bank_account_data --bar 80
openduct app test apps/gocardless_bank_account_data
```
