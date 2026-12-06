# JobNimbus

Contacts and estimates in [JobNimbus](https://www.jobnimbus.com/), the CRM for roofers and contractors: contacts
listed, read, added and updated, estimates listed, and contacts as they are added or change status.

## Source

Written by hand from the JobNimbus Public API collection, <https://documenter.getpostman.com/view/3919598/S11PpG4x>,
read on 2026-12-04: base `https://app.jobnimbus.com/api1/`, `Authorization: Bearer <API key>`, the common query
parameters (`size`, `from`, `sort_field`, `sort_direction`, and `filter` in ElasticSearch's JSON), lists as
`{count, results}`, `GET`, `POST` and `PUT /contacts`, and `GET /v2/estimates`. Labels and descriptions are our own
words. (JobNimbus' newer platform API at developer.jobnimbus.com covers activities and stage dates only.)

## Signing in

**An API key**: in JobNimbus, **Settings** → **API** → **New API key**, pick an access profile and name the
integration. The key has the rights of its access profile.

## Actions

- **List contacts** (`list_contacts`): newest added first (or newest change first), changed since a time, of a workflow
  (record type) or status.
- **Get a contact** (`get_contact`), **Add a contact** (`create_contact`: a name or company, a workflow and one of its
  statuses are needed) and **Update a contact** (`update_contact`).
- **List estimates** (`list_estimates`): number, status, total, subtotal, tax, cost, items, and `related` - the contacts
  and jobs each belongs to (`type: contact`, `id`).

Times (`date_created`, `date_updated`) are Unix seconds: `from_unix()` makes them times.

## Triggers

- **A contact added or moved to another status** (`contact_status`): JobNimbus is asked every 5 minutes for the 300
  contacts changed last; a contact not seen before, or one whose status changed, starts a run with the contact.
  JobNimbus does not document webhooks for its API.

## Not done

- Jobs, tasks, activities, files, products, material and work orders, invoices, payments and account settings.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up contacts - leads changed since a day over
two pages, one read, added and moved on, estimates with their contact, a refusal, and a contact that moved from Lead to
Estimating found by the poll.

```sh
openduct app check apps/jobnimbus --bar 80
openduct app test apps/jobnimbus
```
