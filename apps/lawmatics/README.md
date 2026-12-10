# Lawmatics

Matters (Lawmatics calls them prospects), practice areas and notes in [Lawmatics](https://www.lawmatics.com), the
client intake and marketing software for law firms - each new matter, and the events its webhooks send.

## Source

Written by hand from the Lawmatics API documentation, <https://docs.lawmatics.com> (its published collection,
version 1.23.0), and Lawmatics' guides "API Authentication: OAuth2 Setup" and "Outbound Webhooks" on
help.lawmatics.com, read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

- **Sign in with Lawmatics** (`lawmatics`). Lawmatics support (or the firm's account manager) first turns on
  Developer Settings for the firm. Then whoever adds the credential makes a Developer App at
  <https://app.lawmatics.com/settings/developers> with the callback address shown in the credential's form
  (`https://<your studio>/oauth/callback`) as its callback URL, and types its client id and secret into the
  credential. Lawmatics has no scopes: the app reaches all of the firm's data. Its tokens do not run
  out; to cut one off, remove or reset the app in Lawmatics' settings.
- **A webhook's signing secret** (`lawmatics_webhook`), for the `matter_event` trigger only: the `whsec_...` secret
  Lawmatics shows once when a webhook is made.

## Actions

- **Find matters** (`find_matters`): with all their fields, newest first unless another order is asked for; all, or
  those whose field matches a value (one filter at a time, as Lawmatics allows), such as `practice_area_id` or
  `status`; up to 500 (Lawmatics gives 25 a page).
- **Look up a matter** (`get_matter`): all of a matter's fields; its practice area, stage and source come as ids
  under `relationships`.
- **Add a matter** (`create_matter`) and **Update a matter** (`update_matter`): for a new contact or an existing one,
  with case title and description, practice area, stage, source, owner, lead attorney, tags (which replace the
  matter's tags on an update) and a note.
- **List practice areas** (`list_practice_areas`): each one's id and name, to name a matter's practice area.
- **Add a note** (`add_note`): on a matter, a contact or a company.

## Triggers

- **A new matter** (`new_matter`): each matter added - from an intake form, a call or by hand - asked for every five
  minutes, newest first.
- **An event Lawmatics sends** (`matter_event`): the events the workflow names, such as `matter.converted` (a matter
  moved to Hired). In Lawmatics, **Settings → Webhooks → Add New Webhook**: a name, the workflow's address as the
  HTTPS endpoint and the events; copy the signing secret it shows into a `lawmatics_webhook` credential. Each delivery
  is checked against `X-Lawmatics-Signature` (`sha256=` and the hex HMAC-SHA256 of the timestamp, a dot and the body)
  and must be under five minutes old; one sent again is run once. An event carries ids only (`data.matter_id`): look
  the matter up for the rest. Lawmatics' API reference says `matter.converted` is the one event delivered today,
  while its webhook guide lists more; name those the firm's webhook offers. Webhooks are on Lawmatics' Premium plan,
  and a firm may have two for each event.

## Not done

Contacts and companies, custom forms and their entries, events (appointments), tasks, files, invoices, time
entries, tags, pipelines and users.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, a refusal, two pages of matters, a poll of new
matters and webhook deliveries signed the way Lawmatics' guide describes, with made-up data.
