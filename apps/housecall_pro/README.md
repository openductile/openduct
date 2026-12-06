# Housecall Pro

Customers, their addresses, jobs and notes on jobs in [Housecall Pro](https://www.housecallpro.com), for home
service businesses - to book jobs from a website's requests, and to carry finished work to the books.

## Source

Written by hand from Housecall Pro's public API description (OpenAPI 3, the one behind
<https://docs.housecallpro.com>, read 2026-12-04): its customers, addresses, jobs and job notes, its `Token` sign-in
and its refusals, and its webhook guide. Labels and descriptions are our own words.

## Signing in

Housecall Pro's API is on its MAX plan. An admin makes a key in **My Apps → All Apps → API Key Management →
Generate API Key**, with **Full access** (a read-only key cannot add customers or jobs). Add a Housecall Pro
credential with the key alone; it is sent as `Authorization: Token <key>`.

## Actions

- **Find customers** (`find_customers`): by name, email, phone number or address, every page, each with their
  addresses (and each address's id).
- **Add a customer** (`add_customer`): their name, email, mobile number, company, lead source, notes and tags, and
  an address when one is given; whether Housecall Pro sends them its own notifications.
- **Add an address to a customer** (`add_address`): another property of theirs.
- **Find service zones** (`find_service_zones`): the areas the business works in, or those covering a ZIP code or
  an address - to tell whether a visit is in the area (added 2026-12-04, from the same API description).
- **Find booking windows** (`booking_windows`): the windows a job can be booked in, from the online booking settings
  and each pro's open time, with their start and end in UTC and whether each is free (added 2026-12-04).
- **Make a job** (`create_job`): for a customer at one of their addresses, booked for a day (at any time that day)
  or left unscheduled, with its lines (prices in cents), tags, lead source and notes.
- **Book a job for a time** (`schedule_job`): its start and end, written with their offset (`2026-12-08T15:00:00Z`)
  as booking windows give them, the arrival window, and whether the customer and the pro are told (added 2026-12-04).
- **List jobs** (`list_jobs`): of one work status (`unscheduled`, `scheduled`, `in_progress`, `completed`,
  `canceled`) or all, scheduled to start between two times, or one customer's, newest first - each with when it was
  started and completed (`work_timestamps`) and its amounts (in cents); every page, up to 2,000.
- **Look up a job** (`get_job`): its customer, address, status, schedule and amounts (in cents).
- **List a job's line items** (`list_job_line_items`): each line's name, description, kind (`labor`, `materials`,
  a discount), quantity, unit price and amount, in cents (added 2026-12-04, from the same API description).
- **List a job's invoices** (`list_job_invoices`): each one's number, status, amount and amount due (in cents), and
  when it was sent and paid (blank when not yet).
- **Add a note to a job** (`add_job_note`).

## Triggers

None in the app. Housecall Pro's own **Webhooks** app (My Apps → All Apps → Webhooks, MAX plan) sends its events -
`job.completed`, `invoice.paid`, `customer.created` and the others - to an address you give it: give it a
workflow's webhook address with its token (`?token=...`). Housecall Pro also signs each delivery (`Api-Signature`,
an HMAC-SHA256 of `Api-Timestamp` + `.` + the body), but its guide does not say how the signature is written out, so
the app does not check it.

## Not done

- Technicians assigned and job types.
- Estimates, leads, invoices beyond a job's own, the price book, appointments, tags and changing the company's
  schedule.
- Equipment and serial numbers: the API has no fields for them.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): made-up values in the shape Housecall Pro's API description
gives.

```sh
openduct app check apps/housecall_pro --bar 80
openduct app test apps/housecall_pro
```
