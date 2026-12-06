# Ghostfolio

Your own [Ghostfolio](https://ghostfol.io), the open-source wealth tracker: a shared portfolio's change today, this
year and in all with its holdings, buys and sells imported, and a health check.

## Source

Written by hand from the "Public API" section of Ghostfolio's README
(<https://github.com/ghostfolio/ghostfolio#public-api>, read 2026-12-04), and its source where the README leaves
it: `auth.controller.ts` (the `authToken` answer) and `public.service.ts` (a shared portfolio's fields besides
`performance`). Labels and descriptions are our own words.

## Signing in

- **Address**: your Ghostfolio's, such as `https://ghostfolio.example.com`.
- **Security token** (for **Import activities** only): the account's security token, given when the account was
  made. Each import first trades it for a bearer token (`POST /api/v1/auth/anonymous`), then imports with it.

## Actions

- **Read a shared portfolio** (`get_public_portfolio`): for a portfolio shared with a public link (**My Ghostfolio**
  → **Access** → **Grant access**, type **Public**). `performance` has `1d`, `ytd` and `max`, each a
  `relativeChange` from -1 to 1 (`0.0081` is 0.81%); `holdings` each have `allocationInPercentage`,
  `assetProfile.name` and `symbol`, and `netPerformancePercentWithCurrencyEffect`. Without Ghostfolio Premium
  (`hasDetails: false`) some details are empty. Ghostfolio marks this endpoint experimental. No token needed.
- **Import activities** (`import_activities`): a list of activities, each `type` (`BUY`, `SELL`, `DIVIDEND`, `FEE`,
  `INTEREST` or `LIABILITY`), `symbol`, `dataSource` (`YAHOO`, `COINGECKO`, `MANUAL`...), `date` (ISO 8601),
  `quantity`, `unitPrice`, `fee`, `currency`, and optionally `accountId` and `comment`. One already there is refused
  as a duplicate.
- **Check it is up** (`check_health`): `{status: OK}` when Ghostfolio, its database and Redis answer.

## Triggers

None: Ghostfolio sends no webhooks. Read a shared portfolio on a schedule instead.

## Not done

- Exporting (the README does not say what it gives) and changing asset profiles (admins only).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a shared portfolio, a buy imported
after the token is asked for, a health check, and a duplicate refused.

```sh
openduct app check apps/ghostfolio --bar 80
openduct app test apps/ghostfolio
```
