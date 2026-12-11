# USAspending

US federal spending, from [USAspending.gov](https://www.usaspending.gov): search contract awards by date, industry
code, agency, place and amount, read an award in full and who received it - for a list of new awards in a market and
the companies that won them.

## Signing in

None: the API is open to all, and a step names no credential
(`usaspending: { since: "2026-12-01", naics_codes: ["541512"] }`).

## Actions

- **Search contract awards** (`search_awards`, the default): each award's ID, recipient, amount, dates, awarding
  agency, industry (NAICS) and product (PSC) codes, description and link, the largest first. By period, NAICS or PSC
  codes, agencies, words, recipient, state, amount and set-aside. With a first day and no `date_type`, only awards
  first signed in the period (`new_awards_only`). 100 a page, up to five pages. Dates before 2007-10-01 are refused.
- **Get an award** (`get_award`): everything about one, by the `id` the search gives.
- **Find recipients** (`find_recipients`), **Get a recipient** (`get_recipient`): a company by name or UEI; its
  parent, business types and address.
- **List agencies** (`list_agencies`): the top-level agencies by the full names the search takes.

Every action only reads, so a preview runs it for real.

**People.** Get an award gives, where the recipient reported them, the names and pay of its five highest-paid
executives (`executive_details`). Keep them out of what a model reads.

## Source

Facts (addresses, filters, fields, paging) from the API's own documentation,
<https://api.usaspending.gov/docs/endpoints>, and the contracts it links to in the API's public repository
(`search/spending_by_award.md`, `search_filters.md`, `awards/award_id.md`, `recipient.md`; read 2026-12-06), written
in our own words. The data is published by the US Department of the Treasury. The documentation states no request
limit; a request answered 429 is sent again after a wait.

## Not done

- No trigger: a workflow on a schedule with an `only_new` step does the same.
- Grants, loans and other assistance (their fields differ), sub-awards, transactions, spending by category, and
  downloads.

## Tested

Not run against a live account; tested against recorded exchanges. The recorded exchanges (`tests/`) use made-up companies and awards.
The API needs no account: each action was also called on the live API on 2026-12-06.

```sh
openduct app check apps/usaspending --bar 80
openduct app test apps/usaspending
```
