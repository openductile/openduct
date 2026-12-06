# TutorCruncher

Lessons and clients in [TutorCruncher](https://tutorcruncher.com), the management software for tutoring agencies:
lessons with their students, paying clients, rates and tutors, clients, and TutorCruncher's events (a lesson marked
complete, a lesson booked, a client added) as they happen.

## Source

Written by hand from the TutorCruncher API reference, <https://app.tutorcruncher.com/api/docs/> (its OpenAPI
description, `/api/schema/`), and its help article on webhooks
(<https://help.tutorcruncher.com/en/articles/14182937-webhooks>), read on 2026-12-04: `Authorization: Token <key>`,
`GET /appointments/` and `/appointments/{id}/`, `GET /clients/` and `/clients/{id}/`, pages of up to 100 with a whole
`next` address, and webhooks (`{events: [...]}`, signed in `Webhook-Signature`). Labels and descriptions are our own
words.

## Signing in

**An integration's API key**: in TutorCruncher, **System** → **Settings** → **Integrations** → add an integration; its
private API key reaches everything on its branch, as the admin it belongs to. Give each workflow tool an integration of
its own, so one can be turned off without the others.

## Actions

- **List lessons** (`list_lessons`): by `status` (`planned`, `awaiting-report`, `complete`, `cancelled`, ...), by when
  they start (a day is read in UTC unless the time carries its offset), and by client, tutor or job; up to 1,000.
- **Get a lesson** (`get_lesson`): `start`, `finish`, `units` (hours for an hourly job, lessons otherwise), `topic`,
  `status`, `location`, each student with their paying client and `charge_rate` (`rcras`), each tutor with their
  `pay_rate` (`cjas`), and the job (`service`, with `dft_charge_type`: `hourly`, `one-off`, ...).
- **Find clients** (`find_clients`) and **Get a client** (`get_client`): name, email, phones, address, status,
  `is_taxable`, `available_balance` and `payment_pending`.

## Triggers

- **An event** (`event`): each event of the kinds the workflow lists (`MARKED_AN_APPOINTMENT_AS_COMPLETE` unless it
  names others, such as `CREATED_AN_APPOINTMENT`, `BOOKED_AN_APPOINTMENT`, `CREATED_A_CLIENT`; the full list is
  TutorCruncher's `GET /action-types/`). The run's value is the event: `action`, `verb`, `timestamp`, `actor` and
  `subject` (the lesson or client, with its `id`). Set it up in TutorCruncher: **System** → **Settings** →
  **Integrations**, the integration whose key is in the credential → its webhook URL is the workflow's address.
  TutorCruncher signs each delivery with that key (`Webhook-Signature`); one not signed with it is refused.

## Not done

- Creating and changing lessons, clients, tutors and jobs, invoices, ad hoc charges, payments and reports.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - completed lessons over two pages,
a lesson with its student and rate, a client found and read, a wrong key refused, and the event trigger run, passed over
(another kind of event) and refused (another key).

```sh
openduct app check apps/tutorcruncher --bar 80
openduct app test apps/tutorcruncher
```
