# Cal.com

[Cal.com](https://cal.com), the scheduling app: bookings listed, read, cancelled and no-shows marked, event types and
free times, and each booking made, rescheduled, cancelled, requested, missed or ended as a trigger.

## Source

Written by hand from Cal.com's API v2 description, <https://cal.com/docs/api-reference/v2/openapi.json>, and its
webhooks help page, <https://cal.com/help/webhooks.md>, read on 2026-12-04. Each request sends the `cal-api-version`
its endpoint asks for (bookings list `2026-05-01`, one booking and its changes `2026-02-25`, event types
`2026-06-12`, slots `2024-09-04`). Labels and descriptions are our own words.

## Signing in

**An API key** (`cal_com`): Cal.com's *Settings → Developer → API keys* (it starts `cal_`).

## Actions

- **List bookings** (`list_bookings`): upcoming, past, cancelled, unconfirmed or recurring; of one attendee or
  event type; starting or changed within times; up to 1,000.
- **Get a booking** (`get_booking`): its attendees with their emails, phone numbers and whether they were absent.
- **Cancel a booking** (`cancel_booking`) and **Mark a no-show** (`mark_absent`: an attendee by email, or the host).
- **List event types** (`list_event_types`) and **Find free times** (`get_available_slots`: by day, in a time zone).
- **Who the key belongs to** (`get_me`).

## Triggers

- **A booking made, changed, cancelled or missed** (`booking_event`): the events asked for - `BOOKING_CREATED`
  (when none are named), `BOOKING_RESCHEDULED`, `BOOKING_CANCELLED`, `BOOKING_REQUESTED`,
  `BOOKING_NO_SHOW_UPDATED`, `MEETING_ENDED` and the others Cal.com lists. Turning the workflow on subscribes its
  address with a signing key of its own (POST /v2/webhooks); turning it off deletes the subscription. Each delivery's
  `x-cal-signature-256` is checked. A run gets `event`, `at` and `booking` (Cal.com's `payload`; for
  `MEETING_STARTED` and `MEETING_ENDED`, which Cal.com sends flat, the whole body).

## Not done

Creating and rescheduling bookings, confirming and declining, attendees and guests, recordings and transcripts,
teams, organizations and the platform's OAuth clients, schedules, and Cal.com's EU instance (its API pages do not
name that instance's address).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, a refusal, and the
trigger turned on and off, signed, forged and not asked for. Cal.com's description shows no error body: the refusal
recorded is in the `{status: error, error: {code, message}}` shape it answers with.com account.

```sh
openduct app check apps/cal_com --bar 80
openduct app test apps/cal_com
```
