# Hostaway

Reservations and listings in [Hostaway](https://www.hostaway.com), the vacation rental software: reservations found by
their arrival or departure dates, listing, channel or guest and read one by one, listings' check-in details read,
guests messaged in their reservation's conversation - and each new reservation as it comes.

## Source

Written by hand from the Hostaway Public API Reference, <https://api.hostaway.com/documentation>, read on 2026-12-04:
Authentication, Standard Response, Retrieve a reservations list (with Filtering by date and cursor pagination), the
Reservation object, Retrieve a reservation, Retrieve a listing, Retrieve a conversations list for the reservation,
Send conversation message, Rate limits and Recommendations around polling. Labels and descriptions are our own words.

## Signing in

**Your Hostaway account ID and an API secret** (`hostaway`): in the Hostaway dashboard
(<https://dashboard.hostaway.com>), make an API secret in its API settings; the client ID is your Hostaway account ID.
OpenDuct trades them for a token at `https://api.hostaway.com/v1/accessTokens` (scope `general`); Hostaway's tokens
last 24 months. Times in Hostaway's answers are in UTC, except a listing's check-in and check-out hours, which are the
listing's own.

## Actions

- **Find reservations** (`list_reservations`): arriving or leaving between two dates, at a listing, from a channel, or
  by the guest's name or email; the most recently changed first unless sorted; up to 1,000.
- **Get a reservation** (`get_reservation`): guest, dates, check-in and check-out hours, guests, price, status, door
  code.
- **Get a listing** (`get_listing`): name, address, time zone, check-in and check-out hours, door code, wifi, special
  instructions and house rules.
- **Message a guest** (`send_message`): the reservation's conversation is looked up, then the message is sent in it by
  email, through the booking channel (`channel`), by SMS or WhatsApp. Hostaway sends no attachments this way and allows
  30 messages a minute.

## Triggers

- **A new reservation** (`new_reservation`): each reservation made in the last three days that was not seen before,
  asked for every five minutes. It filters on the day a reservation was made, which Hostaway's newer reservation list
  does; on an account still on the older list Hostaway ignores that filter, so a reservation changed for the first time
  since the workflow began would count as new too - ask Hostaway support to turn the newer list on. Hostaway's unified
  webhooks are not used: the reference does not describe what a delivery holds.

## Not done

Creating, changing and cancelling reservations, calendars and prices, listings' changes, tasks, reviews, financial
reports and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, two pages of
reservations, two refusals in Hostaway's words (one sent with a 200 status) and a poll for new reservations.

```sh
openduct app check apps/hostaway --bar 80
openduct app test apps/hostaway
```
