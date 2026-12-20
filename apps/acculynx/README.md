# AccuLynx

AccuLynx for roofing and exterior contractors: jobs listed, looked up and created as leads; contacts searched and
created; estimates listed.

## Source

Written by hand from AccuLynx's API reference (https://apidocs.acculynx.com, "AccuLynx API V2", read 2026-12-19):
the pages Get Jobs, Get Job by ID, Create Job, Create Contact, Search Contacts and Get Estimates, each with the
OpenAPI definition it carries, and Getting Started. Labels and descriptions are our own words.

## Signing in

- **API key**: made and named at https://my.acculynx.com/apikeys by an AccuLynx customer, for their own account.
  Sent as a bearer token. A software business connecting on customers' behalf must ask AccuLynx for access first.

## Actions

- **List jobs** (`list_jobs`): every page of 25 (up to 1,000), oldest first unless `sort_order` is `Descending`;
  by a span of days over `CreatedDate`, `MilestoneDate` or `ModifiedDate`, by milestones, assigned or not.
- **Look up a job** (`get_job`): AccuLynx does not give unassigned leads or jobs here.
- **Create a job** (`create_job`): for a contact that exists (`contact_id`); made in the Lead milestone with no one
  assigned. An address, when given, needs `street`, `city`, `state`, `country` (two letters, such as `US`) and
  `zip_code` together, or AccuLynx refuses it. It gives the job's `id` and `_link`.
- **Search contacts** (`search_contacts`): `start_date` and `end_date` (when the contact was created) are required
  by AccuLynx, as is a sort, sent as `CreatedDate`, `Descending` unless you say; `search_term` narrows by first
  name, last name or company.
- **Create a contact** (`create_contact`): gives the contact's `id` and `_link`. An email is sent as `Work` and a
  phone as `Mobile` unless you say.
- **List estimates** (`get_estimates`).

## Limits

- Creating jobs and contacts is rate limited (AccuLynx's `RateLimit-*` answer headers say how far).
- Search contacts follows pages by a page's index, as its page of the reference words `pageStartIndex`; the other
  lists by the first record's index. The search's paging is recorded for one page only.
- Appointments, payments, invoices, insurance, documents, messages and milestones are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (jobs over two pages, a contact with and without an email and phone)
and a refusal (400), with made-up data shaped as the reference's schemas and examples.

```sh
openduct app check apps/acculynx --bar 80
openduct app test apps/acculynx
```
