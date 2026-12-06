# Guesty

Reservations, guests and listings in [Guesty](https://www.guesty.com), the short-term rental software: reservations
found by their dates, status, listing or channel and read in full, guests' contact details and listings' check-in
details read, and guests messaged in their reservation's conversation - with each new reservation as it comes.

## Source

Written by hand from Guesty's Open API documentation, <https://open-api-docs.guesty.com>, read on 2026-12-04:
Authentication, Rate Limits, Search Reservations and Retrieve Reservations (the reservations-v3 resources that replace
the reservation endpoints Guesty retires on 1 March 2027), Get guest by id, Get a listing, Post msg (send a message in
a conversation), and the webhooks guide. Labels and descriptions are our own words.

## Signing in

**An Open API client ID and secret** (`guesty`): in Guesty, **Integrations → Developer tools → OAuth applications**,
create an application and copy its client ID and secret (the secret is shown once). OpenDuct trades them for a token at
`https://open-api.guesty.com/oauth2/token` (scope `open-api`) and keeps it for its 24 hours: Guesty makes at most five
tokens a day for one client ID, so give each credential its own application rather than sharing one with another tool.
Guesty's Open API is for property managers' own accounts; marketplace and channel partners are asked to use its partner
programme instead.

## Actions

- **Find reservations** (`search_reservations`): by check-in or check-out date (the listing's local dates), statuses,
  listing, channels, or when they were made or changed; up to 1,000.
- **Get a reservation** (`get_reservation`): its stay, status, booker and guests, channel, conversation, key code,
  special requests and notes.
- **Get a guest** (`get_guest`): name, emails, phones, preferred language, whether they stayed before.
- **Get a listing** (`get_listing`): title, nickname, address, time zone, check-in and check-out times and how guests
  get in.
- **Message a guest** (`send_message`): in the reservation's conversation, through the booking channel (`platform`),
  email, SMS or WhatsApp, or as a note.

## Triggers

- **A new reservation** (`new_reservation`): each reservation made since the last look, of the statuses named,
  asked for every few minutes. Guesty's own webhooks are signed with Svix keys that OpenDuct's webhook check does not
  read, so this trigger asks instead.

## Not done

Creating and changing reservations, quotes, payments and the guest folio, calendars and pricing, listing changes,
tasks, reviews, owners, and Guesty's webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, two pages of
reservations, a refusal in Guesty's words and a poll for new reservations.

```sh
openduct app check apps/guesty --bar 80
openduct app test apps/guesty
```
