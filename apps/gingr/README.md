# Gingr

Gingr for pet boarding, daycare and grooming: bookings listed and made, pets found and looked up, and pet parents
found.

## Source

Written by hand from Gingr's API description (OpenAPI 3.0.0, "Gingr API" 1.9.5,
https://docs.gingr.io/documentation/swagger.json) and the request collection published beside it, read 2026-12-19.
Labels and descriptions are our own words.

## Signing in

- **API key**: in Gingr, **Settings → Integrations → API Keys**. Sent in `X-Api-Key`.
- **Subdomain**: the first part of your Gingr address - `mykennel` for `mykennel.gingrapp.com`. Sent in a
  `subdomain` header on every call.
- **The API's address**: Gingr's description names no server address (its published collection holds a
  placeholder), so the credential asks for it: the address Gingr gave you for its API, without `/v1`.

## Actions

Gingr speaks JSON:API: each record is `{type, id, attributes}`, and the fields are under `attributes`
(`value.attributes.status`).

- **List bookings** (`list_bookings`): those starting between `start_date` and `end_date` (Gingr asks for at least
  one filter; this one is always sent), every page of 100; one parent's, some pets', some locations', or of a
  status with the status's own span of days.
- **Make a booking** (`create_booking`): a location, a booking type, a parent and their pets, with dates
  (`2026-12-22`), times (`02:00 PM`) and notes. Gingr checks capacity, immunizations and agreements, and gives a
  booking for each pet.
- **Find pets** (`list_pets`): by name, the parent's email or cell phone, parents' ids, or active. At least one is
  needed: with none the step stops before anything is sent.
- **Look up a pet** (`get_pet`).
- **Find parents** (`list_parents`): by first or last name (3 letters or more), email, cell phone or when added.

## Limits

- Invoices, payments, check-in and checkout, immunizations, memberships, packages and the settings lists are not
  done; nor are a booking's services, lodging and repeats.
- Requests are rate limited; Gingr answers 429 when over.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds a recording for each action (bookings over two pages and with a list filter), the pets refusal made
before sending, and a refusal of Gingr's (422, the description's own example), with made-up data shaped as the
description's schemas.

```sh
openduct app check apps/gingr --bar 80
openduct app test apps/gingr
```
