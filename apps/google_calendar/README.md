# Google Calendar

Events of a [Google Calendar](https://calendar.google.com): read and added.

## Your OAuth client at Google (made by whoever adds the credential)

1. In the [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and turn on the
   **Google Calendar API**.
2. **APIs & Services → OAuth consent screen**: set it up (Internal, for your own Google Workspace; External
   otherwise), with the scope `https://www.googleapis.com/auth/calendar.events`.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in the credential's form in OpenDuct (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret**: the credential's form asks for them.


## Connecting an account

Under Credentials, add a Google Calendar credential and **Connect**.

## Actions

- **List events** (`list_events`): of your own calendar (`primary`) or another's id, between two times; every page.
- **Add an event** (`add_event`): title, start and end (with their time zone offset, or a `timezone`), and who is
  asked. See *Booking safely* below for `key`, `tell_guests`, `timezone` and `meet`.
- **Add an all-day event** (`add_all_day_event`): from its first day to its last, both included, shown as free unless
  asked (written from Google's Events reference, read 2026-12-04; tested with recorded exchanges only).
- **Look up an event** (`get_event`, by its id or by the key it was added with) and **Change an event**
  (`update_event`): only what is given changes - title,
  times, description, colour (1 to 11) and private properties a workflow keeps on the event. Tested with recorded
  exchanges only (added 2026-12-03).
- **Delete an event** (`delete_event`): by its id; guests told only when asked (written from Google's "Events: delete",
  read 2026-12-04; tested with recorded exchanges only).

## Booking safely

Written from Google's Events reference ("Events: insert", "Events: get" and the Events resource), read 2026-12-19.

- **The same booking never twice.** Give **Add an event** a `key` of your own - an order number, the id of the
  request, anything that is the same when the same booking is tried again. The event's id is made from the key, and
  a calendar holds one event of an id: a second try with the same key - a run started twice, a "yes" given twice -
  is refused by Google, adds nothing and e-mails nobody again. The step then fails saying so; **Look up an event**
  with the same `key` gives the event that is there. To answer either way, look it up first and add only when it is
  not found, or put **Add an event** in a step that goes on when it fails. Google says a clash of ids is not always
  seen at the moment an event is made, so two tries within the same moment may both pass. An event deleted since
  still holds its id (its `status` is `cancelled`): book again with a new key.
- **Invitations only when asked.** Nobody is e-mailed unless `tell_guests` is on; then Google e-mails everyone
  listed. Left to itself Google would e-mail the guests outside Google Calendar, so the step always says which.
  Google warns that an event made with no notice may not reach a guest whose calendar is not Google's: turn
  `tell_guests` on once the booking is certain.
- **Say the time zone.** `timezone` (such as `Europe/London`) is written on the event's start and end; the times may
  then be given without an offset (`2026-12-22T16:30:00`), and 16:30 stays 16:30 there.
- **A meeting link.** `meet: true` asks Google for a Meet link, which comes back as `hangoutLink` once Google has made
  it (look the event up if the answer does not have it yet).

## Triggers

- **A new event** (`new_event`) and **An event added or changed** (`changed_event`), asked every 5 minutes, in one
  calendar (`primary` for your own). Each poll asks for what changed since the newest change it dealt with.

## Tested

Run against a live test account on 2026-11-16 (a Google account): List events and Add an event (nobody asked) worked.
Triggers are tested against recorded exchanges only.

Recorded exchanges from Google's documented requests and answers (`tests/`).

The key, the time zone, the Meet link and looking an event up by its key (added 2026-12-19) are tested against
recorded exchanges only: a key holding spaces and signs made into an id Google takes (worked out apart from
OpenDuct), the same key again refused with 409, an invitation sent only when asked, and a Meet link.

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
