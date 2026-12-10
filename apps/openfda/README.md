# openFDA

The US Food and Drug Administration's open data on medical devices, from [openFDA](https://open.fda.gov): 510(k)
clearances, premarket approvals, recalls and registered establishments - for a list of newly cleared devices and the
companies behind them, or a watch on a product code.

## Signing in

- **No key, or a free API key** (`openfda`): with no key, openFDA allows 240 requests a minute and 1,000 a day for
  each address; with a key, 240 a minute and 120,000 a day. A key is free: <https://open.fda.gov/apis/authentication/>
  sends one by e-mail. It is sent as `api_key` in the address; with none, nothing is sent.

## Actions

- **Search 510(k) clearances** (`list_510k`, the default): by decision date, review panel, product code, applicant,
  country or state, the newest decision first; `search` adds conditions in openFDA's own search words.
- **Get a 510(k) clearance** (`get_510k`): one by its K number.
- **Search premarket approvals (PMA)** (`list_pma`): decisions on approval applications and their supplements.
- **Search device recalls** (`list_device_recalls`): by the day posted, firm, product code or state.
- **Search registered device establishments** (`list_device_establishments`): by state, country, name or a listed
  product code.

Every action only reads, so a preview runs it for real. Lists read up to five pages (100 a page unless `limit` says,
1,000 at most).

**A search that matches nothing gives no records**: openFDA answers it with 404 and "No matches found!", and the
four lists read that answer as an empty list (`none_found` in the definition). A search word openFDA does not know
is answered the same way, so it gives no records too. Any other refusal - a search openFDA cannot read, too many
requests - fails the step in openFDA's words, and so does a K number it does not have (`get_510k`).

**People.** A clearance names the applicant's contact person, and an establishment its official correspondent, as
FDA publishes them. They are in the step's result; keep them out of what a model reads.

## Source

Facts (addresses, fields, search syntax, paging, limits) from openFDA's own documentation at
<https://open.fda.gov/apis/> (read 2026-12-06), written in our own words. openFDA's data is in the public domain
(CC0); its terms (<https://open.fda.gov/terms/>) ask, without requiring it, for the credit "Data provided by the U.S.
Food and Drug Administration (https://open.fda.gov)", and say the data is unvalidated and not for medical decisions.

## Not done

- No trigger: a workflow on a schedule with an `only_new` step does the same.
- Drugs, food, tobacco and animal data; device adverse events, classifications and UDI.

## Tested

Not run against a live account; tested against recorded exchanges. The recorded exchanges (`tests/`) use made-up companies and people.
The API needs no account: each action was also called on the live API on 2026-12-06, with no key.

```sh
openduct app check apps/openfda --bar 80
openduct app test apps/openfda
```
