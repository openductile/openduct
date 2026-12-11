# FDIC BankFind

US banks insured by the Federal Deposit Insurance Corporation, from the
[BankFind Suite](https://api.fdic.gov/banks/docs/): institutions by state and size, their quarterly
financials and their branches - for a list of banks of a size in a state.

## Signing in

- **No key, or a free API key** (`fdic`): the FDIC does not require a key for now, and recommends one; it is asked
  for at <https://api.fdic.gov/banks/docs/> and sent as `api_key` in the address. With none, nothing is sent.

## Actions

- **Search banks** (`list_institutions`, the default): by state, total assets, name or city, the largest first; open
  banks only unless `include_closed`. `filters` adds conditions in the FDIC's own filter words.
- **Get a bank** (`get_institution`): one by its FDIC certificate number.
- **A bank's quarterly financials** (`list_financials`): assets, deposits, net loans, equity, net income, return on
  assets and equity, net interest margin, the latest quarter first.
- **A bank's branches** (`list_branches`): a bank's offices, or every bank's offices in a state or city.

**Money is in thousands of dollars**, as the FDIC reports it: `assets: 1974176` is $1.97 billion, and `min_assets:
500000` asks for $500 million or more. Every action only reads, so a preview runs it for real. Lists read up to five
pages (200 a page unless `limit` says, 1,000 at most).

No person is named in what these actions give: a bank, its addresses and its figures.

## Source

Facts (addresses, parameters, fields, limits) from the API's own documentation and description,
<https://api.fdic.gov/banks/docs/> (`swagger.yaml` and the `*_properties.yaml` files; read 2026-12-06), written in
our own words. The documentation states no request limit; a request answered 429 is sent again after a wait.

## Not done

- No trigger: a workflow on a schedule with an `only_new` step does the same.
- Bank failures, structure changes (history), summary of deposits, industry summaries and demographics.

## Tested

Not run against a live account; tested against recorded exchanges. The recorded exchanges (`tests/`) use made-up banks. The API needs
no account: each action was also called on the live API on 2026-12-06, with no key.

```sh
openduct app check apps/fdic --bar 80
openduct app test apps/fdic
```
