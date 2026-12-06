# AddEvent

[AddEvent](https://www.addevent.com) makes "add to calendar" pages and buttons for events: events made, changed,
found and read - each with its landing page, where a person adds it to Google, Outlook, Apple or another calendar -
their calendars, and RSVP attendees added.

## Source

Written by hand from AddEvent's Calendar and Event API (v2.14.0) reference, <https://docs.addevent.com>, read on
2026-12-04: Authentication, Create, Update, Retrieve and Search events, Search calendars, Create an RSVP attendee,
and Response codes & errors (`{error_id, message}`). Labels and descriptions are our own words.

## Signing in

**An API key** (`addevent`): AddEvent's dashboard, *Account → Settings*. AddEvent's free Hobby plan has no API
access.

## Actions

- **Make an event** (`create_event`), **Change an event** (`update_event`) and **Get an event** (`get_event`): its
  title, start and end (`YYYY-MM-DD hh:mm:ss`) in a time zone, description, location, organizer, reminder and data of
  one's own (`custom_data`); `link_long` and `link_short` are its add-to-calendar page.
- **Find events** (`list_events`): on some calendars, between times, with words, or by a value in `custom_data`;
  up to 500.
- **List calendars** (`list_calendars`).
- **Add an RSVP attendee** (`add_rsvp_attendee`): going, maybe or not going, with their name; AddEvent's own emails
  only when `notify` is on.

## Not done

Deleting events, calendar subscribers, RSVP lists and updates, landing page and form templates, saved locations,
analytics and AddEvent's webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action and a refusal.

```sh
openduct app check apps/addevent --bar 80
openduct app test apps/addevent
```
