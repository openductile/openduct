# ClinicalTrials.gov

The US registry of clinical studies, [ClinicalTrials.gov](https://clinicaltrials.gov): search studies by status,
phase, sponsor class, condition, treatment, place and dates, and read one - for a list of studies that have just
started recruiting and the companies that sponsor them.

## Signing in

None: the API is open to all, and a step names no credential
(`clinicaltrials_gov: { status: RECRUITING, sponsor_class: INDUSTRY }`).

## Actions

- **Search studies** (`search_studies`, the default): each study's NCT number, title, status, phases, lead sponsor
  and its class, conditions, treatments, enrollment, dates, countries (one for each site) and link, the most recently
  updated first. `advanced` adds conditions in the registry's own search words. Up to five pages (100 a page unless
  `page_size` says, 1,000 at most). People's names and contact details are left out.
- **Get a study** (`get_study`): the whole record by NCT number, or only the fields asked for.
- **Count studies** (`count_studies`): how many match, without reading them.

Every action only reads, so a preview runs it for real.

**People.** Get a study gives the registry's record as it is, with the names, phone numbers and e-mail addresses of
the study's contacts and officials where the sponsor published them. Keep them out of what a model reads.

## Source

Facts (addresses, parameters, search areas, paging) from the API's own documentation,
<https://clinicaltrials.gov/data-api/api> (version 2; read 2026-12-06), written in our own words. The registry is
run by the US National Library of Medicine; its terms are at <https://clinicaltrials.gov/about-site/terms-conditions>.
The documentation states no request limit; a request answered 429 is sent again after a wait.

## Not done

- No trigger: a workflow on a schedule with an `only_new` step does the same.
- Results data, the field statistics and the list of search areas.

## Tested

Not run against a live account; tested against recorded exchanges. The recorded exchanges (`tests/`) use made-up studies and sponsors.
The API needs no account: each action was also called on the live API on 2026-12-06.

```sh
openduct app check apps/clinicaltrials_gov --bar 80
openduct app test apps/clinicaltrials_gov
```
