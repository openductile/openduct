# Marketstack

Stock market data from [Marketstack](https://marketstack.com): daily and within-the-day prices, a stock's price now,
splits and dividends, tickers and the companies behind them, exchanges, indices and commodities - for a daily price
in a sheet, an alert on a close, or a portfolio report.

Written by hand, in our own words, from Marketstack's own API description, version 2.0.0 (OpenAPI 3.0.0) - the one
its [documentation](https://docs.apilayer.com/marketstack/docs/api-documentation) shows:
<https://api.swaggerhub.com/apis/apilayer-863/MarketstackAPIv2/2.0.0/swagger.json>, read 2026-11-28. It names no
licence, so it was read for the facts only and nothing was copied. `openduct app from-openapi` reads it (46
operations); the app is written by hand for plainer names and the answers opened up, with 17 of them.

## Signing in

- **An API access key** (`marketstack`): the key shown in the account's dashboard at Marketstack. It is sent in the
  address (`access_key=`), as the description says.

## Actions

Prices:

- **Get the latest end-of-day prices** (`get_latest_eod`, the default), **Get end-of-day prices** (`get_eod`, a
  range of dates) and **Get end-of-day prices for a date** (`get_eod_for_date`): for one or more symbols with commas;
  each record has `open`, `high`, `low`, `close`, `volume` and the adjusted prices.
- **Get prices within the day** (`get_intraday`) and **Get the latest price within the day**
  (`get_latest_intraday`): US stocks, from every minute to every 24 hours.
- **Get a stock's price now** (`get_stock_price`).

Stocks and companies:

- **Search tickers** (`search_tickers`), **Look up a ticker** (`get_ticker`) and **Get a company's details**
  (`get_company_info`).
- **List stock splits** (`list_splits`) and **List dividends** (`list_dividends`).

Markets:

- **List stock exchanges** (`list_exchanges`) and **Look up a stock exchange** (`get_exchange`, by its MIC).
- **List market indices** (`list_indices`) and **Get a market index** (`get_index`).
- **Get a commodity's price** (`get_commodity_price`): one request a minute, as Marketstack allows.
- **List currencies** (`list_currencies`).

None changes anything, so a preview runs it for real. Each is one request of the plan's month. Lists give one page
(100 unless `limit` says): `offset` asks for the next. Which actions and how close together prices may be depends on
the Marketstack plan; one the plan does not include is refused in Marketstack's words.

## Triggers

- **A new end-of-day price** (`new_daily_price`): each symbol's price of a new trading day, looked for every 6
  hours; each look is one request. The first look notes what is there and runs nothing.

## Not done

- Prices by exchange or by ticker in the address (the same data as the actions above), analyst ratings, bonds, ETFs
  and their holdings, a commodity's price history, the SEC's company filings and facts, and time zones.
- The next page asked for by itself.
- The older API, version 1.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API description with made-up companies and prices (`tests/`): every action, an
action the plan does not include refused (403) and a month's requests used up (429), both in the words the description
gives, and the trigger's first poll and a new day's price.

```sh
openduct app check apps/marketstack --bar 80
openduct app test apps/marketstack
```
