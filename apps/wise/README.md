# Wise

Exchange rates, profiles and multi-currency balances in [Wise](https://wise.com), through the Wise Platform API.

## Source

Written by hand from the Wise Platform API reference, <https://docs.wise.com/api-reference> (version 2026Q4, read
2026-12-04): its production server `https://api.wise.com/2026Q4`, **Retrieve current rates** (`GET /rates`), **List
profiles** (`GET /profiles`) and **List balances** (`GET /profiles/{profileId}/balances`). The labels and
descriptions are our own words.

## Signing in

**A personal API token** (`wise`): made in your Wise account's settings, under API tokens (a read-only token is
enough for everything here). It is sent as `Authorization: Bearer <token>`.

## Actions

- **Get exchange rates** (`get_rates`, the default): Wise's rate from one currency to another (`source` EUR, `target`
  USD) now, or at a past `time`; every currency's when no pair is named; or a pair's rates over a period (`from`,
  `to`, one rate a `day`, `hour` or `minute`). Always a list, each with `rate`, `source`, `target` and `time`.
- **List profiles** (`list_profiles`): the token's user's personal and business profiles, with their ids.
- **List balances** (`list_balances`): a profile's balances, one per currency, with the amount that can be spent
  (`amount.value`); the savings balances (jars) too with `savings: true`.

## Triggers

None.

## Not done

- Quotes, recipients and transfers (sending money), balance statements, and cards.
- Wise's webhooks (balance and transfer events).
- Signing in as a partner (OAuth client credentials or a user's token).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the reference above, with
made-up data.

```sh
openduct app check apps/wise --bar 80
openduct app test apps/wise
```
