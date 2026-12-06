# Calendly

Bookings made through [Calendly](https://calendly.com), and who booked them.

## Signing in

In Calendly, **Integrations → API and webhooks → Personal access tokens → Generate new token**. Put it in a Calendly
credential.

## Actions

- **Who I am** (`me`): your user's address, which the next one asks for.
- **List bookings** (`list_bookings`): active or canceled, from a time on; every page.
- **Who booked a booking** (`list_invitees`): every page.
- **Make a one-time booking link** (`create_link`): for one event of a type, used once.

## Triggers

- **A new booking (or one cancelled)** (`new_booking`): each booking (`invitee.created`) or cancellation
  (`invitee.canceled`, if asked for in `events`), as Calendly sends it, signed. Turning the workflow on subscribes the
  address to your bookings (a paid Calendly plan has webhooks); turning it off ends the subscription.

## Tested

Run against a live test account on 2026-11-16 (a Calendly account): Who I am, List bookings and Who booked a booking
worked. Triggers are tested against recorded exchanges only.

Recorded exchanges from Calendly's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
