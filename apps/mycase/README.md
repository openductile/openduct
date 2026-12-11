# MyCase

Leads, clients and cases in [MyCase](https://www.mycase.com), the case management software for law firms - and each
new lead as it is added.

## Source

Written by hand from MyCase's API reference, <https://mycaseapi.stoplight.io/docs/mycase-api-documentation>, read on
2026-12-04: Getting Started (OAuth 2.0), Error Handling, Cursor-based Pagination, Leads, Clients, Cases and
Webhooks. Labels and descriptions are our own words.

## Signing in

- **Sign in with MyCase** (`mycase`). MyCase's API is part of its Advanced tier, and MyCase issues the client itself:
  a firm admin asks MyCase support, in writing, for API credentials, giving the callback address shown in the
  credential's form (`https://<your studio>/oauth/callback`) as the redirect URL and whether it may read only or also
  write. The client id and secret MyCase sends are typed into the credential. The person who connects needs the
  MyCase permission "Manage your firm's preferences, billing, and payment options". Access tokens last a day and
  are renewed with the refresh token (which lasts two weeks), so a credential not used for two weeks must be
  connected again. MyCase shows its token exchange as JSON; OpenDuct sends it as a form, as OAuth 2.0 sets out.

## Actions

- **Find leads** (`find_leads`), **Look up a lead** (`get_lead`), **Add a lead** (`create_lead`) and **Update a
  lead** (`update_lead`): by email address, name, mobile number or a time they changed after; with what the lead is
  about, its referral source and custom fields. MyCase asks for the first and last name on every update.
- **Find clients** (`find_clients`) and **Add a client** (`create_client`): people, by email address, name or phone
  number; a new one with its people group and notes.
- **Find cases** (`find_cases`) and **Look up a case** (`get_case`): open or closed cases, with their practice area,
  stage, dates, balance and the clients' names and email addresses.

Lists read up to 1,000 records a page and follow MyCase's `Link` header to the next.

## Triggers

- **A new lead** (`new_lead`): each lead added, asked for every five minutes (the leads changed since the poll
  before, with ten minutes to spare, of which those added since then run). An older lead that is only changed does
  not run. MyCase can also send webhooks, but documents neither what a delivery holds nor how it is signed, so they
  are not used.

## Not done

Webhooks, companies, contacts' notes, documents, events, tasks, time entries, invoices and custom field set-up.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, a refusal, two pages of leads and two polls of the
trigger, with made-up data.
