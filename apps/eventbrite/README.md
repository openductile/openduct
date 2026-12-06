# Eventbrite

Events, their attendees and their orders in [Eventbrite](https://www.eventbrite.com), through its API v3.

## Source

Written by hand from the Eventbrite API v3 reference, <https://www.eventbrite.com/platform/api> (read 2026-12-04:
Retrieve an Event, List Attendees by Event with its `status` and `changed_since` filters, Retrieve an Attendee,
Retrieve Order by ID), its guides Obtaining Attendee Information and Using Questions, and Eventbrite's own SDKs, all
MIT: `eventbrite/eventbrite-sdk-javascript` (the address `https://www.eventbriteapi.com/v3`, the Bearer token, paged
answers continued by `continuation` or `page`), `eventbrite/eventbrite-sdk-ruby` (the fields of an event, an attendee
and an order, and an error's answer) and `eventbrite/eventbrite-sdk-python` (a webhook's `api_url`). The labels and
descriptions are our own words.

## Signing in

**A private token** (`eventbrite`): in Eventbrite, **Account settings** → **Developer links** → **API keys**; the
key's private token. It is sent as `Authorization: Bearer <token>` and sees the events of the account it belongs to.

## Actions

- **Look up an event** (`get_event`): name (`name.text`), start and end (local and UTC), its page and status.
- **List an event's attendees** (`list_event_attendees`, the default): those `attending`, `not attending` or
  `unpaid`, or changed since a time; each with `profile` (`first_name`, `last_name`, `name`, `email`, `addresses`),
  `answers` (the order form's own questions: each with `question` and `answer`), ticket type, `order_id`, status and
  `checked_in`, `cancelled`, `refunded`; every page.
- **Look up an attendee** (`get_attendee`).
- **Look up an order** (`get_order`): who placed it (`name`, `first_name`, `last_name`, `email`), its status, its
  `event_id` and when it was placed. Its attendees are those of the event with its `order_id`.

## Triggers

None here. Eventbrite's webhooks (added in its developer settings, or by its API) post a small JSON to an address,
with `api_url`: the address of the order or attendee that changed. They are not signed: a workflow's webhook trigger
with a token in its address takes them, and **Look up an order** reads the order whose id ends the `api_url`.

## Not done

- Creating and changing events, ticket classes, venues and discounts; check-ins; reports; registering webhooks.
- Expansions (`expand=`), whose names for each object the reference read did not list.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the reference and the SDKs
above, with made-up data.

```sh
openduct app check apps/eventbrite --bar 80
openduct app test apps/eventbrite
```
