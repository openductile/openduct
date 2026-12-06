# Humanitix

Events, orders and tickets in [Humanitix](https://humanitix.com): your events with their dates and ticket types, each
order's buyer and totals, each ticket's holder and check-in, checking in at the door, and a run for each new order of
an event.

## Source

Written by hand from Humanitix's Public API description, <https://api.humanitix.com/v1/documentation> (OpenAPI 3.0,
version 1.32.0), and its help page
<https://help.humanitix.com/en/articles/8888275-public-api-documentation>, both read on 2026-12-04: the `x-api-key`
header, events, an event's orders and tickets (newest first, pages from 1 of up to 100, `since`), one event, order or
ticket, checking a ticket in, tags, the market (`overrideLocation`) and the `{statusCode, error, code, message}`
refusals. Labels and descriptions are our own words.

## Signing in

**An API key**: the account owner makes one in the Humanitix console (**Account** → **Advanced** → **API keys**; the
account must be verified first), with the scopes the actions need - reading events, orders and tickets, and checking
in for Check in a ticket. A key reaches only your own account's events, not events other hosts share with you.
**Market** (optional): when your events are in another Humanitix market than your account's - a country code such
as `AU`, `NZ`, `US`, `GB`, `CA`, or `DE` for the EU.

## Actions

- **List your events** (`list_events`): newest first; only those not over yet, or changed since a time; up to 2,000.
- **Get an event** (`get_event`): with its ticket types, dates and venue.
- **List an event's orders** (`list_orders`): completed orders, each with the buyer's name, email and mobile, whether
  they agreed to hear from you (`organiserMailListOptIn`), totals and answers; for one date or changed since a time.
- **Get an order** (`get_order`).
- **List an event's tickets** (`list_tickets`): each holder, type, price, seat and check-in; complete or cancelled.
- **Get a ticket** (`get_ticket`).
- **Check in a ticket** (`check_in`): as scanning it at the door; twice changes nothing.
- **List your tags** (`list_tags`).

## Triggers

- **A new order for an event** (`new_order`), asked every 5 minutes: Humanitix sends no webhooks (its help page says
  so), so the event's orders are read, newest first, and each one not seen before starts a run. The first poll notes
  the orders there and runs nothing.

## Not done

- Ticket transfers and check-outs, public event listings, and the Alpha endpoints (publishing events, resending
  confirmations), which need Insider Labs.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - upcoming events in the EU market,
an event, an event's orders changed since a time, an order, an event's complete tickets, a ticket, a check-in, tags, a
refusal in Humanitix's words, and the trigger's first poll and a new order after it.

```sh
openduct app check apps/humanitix --bar 80
openduct app test apps/humanitix
```
