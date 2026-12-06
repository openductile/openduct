# Cloudbeds

Reservations in [Cloudbeds](https://www.cloudbeds.com), the software hotels, hostels and inns run on: reservations
found by arrival, departure, booking date, status or guest and read with their rooms and balance, checked in or out
or otherwise changed, noted for the front desk - and an event as reservations are made or changed.

## Source

Written by hand from Cloudbeds' developer documentation, <https://developers.cloudbeds.com>, read on 2026-12-04:
Quickstart Guide - API Authentication for self-service API users, Property and Group Account API Access, the PMS API
v1.3 reference (getReservations, getReservation, putReservation, postReservationNote, postWebhook, deleteWebhook) and
the Webhooks guide. Labels and descriptions are our own words.

## Signing in

**A property API key** (`cloudbeds`): in Cloudbeds, **Account → Apps & Marketplace → API Credentials**, add
credentials (a redirect address of `https://localhost` will do), then **Create** in the row's API Key column and tick
the scopes: `read:reservation` to read, `write:reservation` to change and note. The key (it starts `cbat_`) is shown
once. It is sent as `x-api-key`. Cloudbeds includes API access in some packages and adds it on request (at a cost) to
others, and asks that the user who makes the key has the "API and Integration" role. Keys not used for 30 days lapse.
Cloudbeds recommends keys over its alternative OAuth sign-in, which is not offered here.

## Actions

- **Find reservations** (`list_reservations`): arriving or leaving between two dates, booked or changed since a time,
  of a status, by the main guest's name, of some properties, with each guest's details when asked; up to 1,000.
- **Get a reservation** (`get_reservation`): the main guest's name and email, dates, estimated arrival time, status,
  source, total, balance and rooms.
- **Change a reservation** (`update_reservation`): its status (checked in, checked out, canceled, no show, ...),
  estimated arrival time or check-out date.
- **Add a note to a reservation** (`add_note`).

## Triggers

- **A reservation made or changed** (`reservation_event`): made (by default), or - as chosen - its status, dates or
  room changed, a note changed, or deleted. Turning the workflow on subscribes it through `postWebhook` with a header of
  its own (`X-OpenDuct-Token`) holding a secret; a delivery without it is refused. Cloudbeds does not sign deliveries,
  so this header is the check. A run gets what Cloudbeds sends: the event, property and reservation ids, and for some
  events the dates or status - read the rest with **Get a reservation**. Turning the workflow off deletes the
  subscription.

## Not done

Making reservations, rooms and rates, guests, payments and folios, housekeeping, and the Data Insights and accounting
APIs.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, two pages of
reservations, two refusals in Cloudbeds' words, deliveries (accepted, forged, of another kind) and subscribing and
unsubscribing.

```sh
openduct app check apps/cloudbeds --bar 80
openduct app test apps/cloudbeds
```
