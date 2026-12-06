# Buildium

Leases, tenants, rent owed, units, listings and resident requests in [Buildium](https://www.buildium.com), the
property management software - and the events its webhooks send as tasks, leases, listings and the rest change.

## Source

Written by hand from Buildium's Open API reference, <https://developer.buildium.com> (its OpenAPI 3.0 description),
read on 2026-12-04: API keys (`x-buildium-client-id`, `x-buildium-client-secret`), the sandbox, `limit`/`offset`
paging with `X-Total-Count`, the `{UserMessage, ErrorCode, Errors}` refusals, Leases, Lease outstanding balances,
Lease tenants, Rental units, Listings, Tasks, Resident requests, and Webhooks (events and their signature check).
Labels and descriptions are our own words.

## Signing in

- **An API key** (`buildium`): an administrator turns the Open API on (**Settings → Application settings → Api
  settings**), then makes a key under **Settings → Developer Tools → Create API Key**, ticking the data it may reach
  (Leases, Outstanding Balances, Tenants, Units, Listings, Tasks - add Edit for opening requests). The secret is shown
  once. Buildium's Open API is part of its Premium plan.
- **A sandbox API key** (`buildium_sandbox`): the same, for Buildium's sandbox account (apisandbox.buildium.com).

## Actions

- **List leases** (`list_leases`): active, past or future, ending by a date, starting from one, of a property, a
  unit or a tenant's name, changed since a time - with rent, the day rent is due and the current tenants; every page.
- **Get a lease** (`get_lease`).
- **List rent owed** (`list_outstanding_balances`): the leases that owe money, by age of the debt; those with nothing
  owed or a credit are left out.
- **Find tenants** (`list_tenants`) by name, phone, email, unit number and lease status, and **Get a tenant**
  (`get_tenant`): emails, phones by kind, address and SMS consent.
- **Get a unit** (`get_unit`): bedrooms, bathrooms, size, market rent, listed and occupied.
- **List listings** (`list_listings`) and **Get a unit's listing** (`get_listing`): asking rent, deposit, terms,
  available date, the online application's address, contact, property and unit.
- **Get a task** (`get_task`): any kind of task, with who asked.
- **List resident requests** (`list_resident_requests`) and **Open a resident request** (`create_resident_request`):
  for a tenant's lease, with priority, due date, the staff user it is assigned to, entry permission and pets.

Buildium's filters that take several values (such as several lease statuses) are given one value here.

## Triggers

- **Something changes in Buildium** (`event`): each event a Buildium webhook sends for the events the workflow names
  - `Task.Created`, `Lease.Created`, `Listing.Created`, `LeaseTransaction.Created` and the others Buildium lists -
  with the ids of what changed; read it in full with the matching action. In Buildium, **Settings → Developer Tools →
  Webhooks → Add webhook**, with the workflow's address as the URL and those events; put the webhook's secret key in
  the credential's webhook secret. Each delivery is checked against `buildium-webhook-signature` (HMAC-SHA256 of the
  timestamp, a full stop and the body, Base64); one sent again is run once. Webhooks are set up in Buildium's own pages:
  turning a workflow on registers nothing.

## Not done

Payments, charges and other lease transactions, rent schedules, applicants, associations, owners, vendors, bills,
work orders, files, and changing leases, tenants or listings.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, two pages of leases,
a refusal in Buildium's words, a signed delivery (made with a tool of our own as Buildium's guide says), a forged one
and an event not asked for.

```sh
openduct app check apps/buildium --bar 80
openduct app test apps/buildium
```
