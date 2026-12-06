# Little Green Light

Donors and gifts in [Little Green Light](https://www.littlegreenlight.com), the donor database for nonprofits:
constituents found, read and added, gifts found, read and entered, and each new gift as it is entered.

## Source

Written by hand from LGL's REST API reference, <https://api.littlegreenlight.com/api-docs/>, with its Swagger
description (`/api-docs/json/api-docs.json`) and its static page (`/api-docs/static.html`), read on 2026-12-04: the API
key as a bearer token, `GET /constituents/search`, `GET /constituents/{id}`, `POST /constituents`,
`GET /gifts/search`, `GET /gifts/{id}`, `POST /constituents/{id}/gifts`, the search terms in `q[]`, pages by
`next_link`, `expand`, and the `{error, description}` refusal. Labels and descriptions are our own words.

## Signing in

**An API key**: an LGL administrator opens **Settings** → **Integration settings** → **LGL API** and makes a key. When
that link is missing, LGL turns the API on after a note to its support saying what it is for.

## Actions

- **Find constituents** (`find_constituents`): by LGL's search terms joined with `;` - `name=Weber`,
  `eaddr=ana@mail.example`, `phone_number=...`, `city=Portland`, `postal_code=97205`,
  `updated_from=2026-12-01T00:00:00Z`, ...; each with its email addresses, phone numbers and street addresses; up to
  1,000.
- **Get a constituent** (`get_constituent`): names, salutation, addressee, email addresses, phone numbers, street
  addresses, groups and memberships.
- **Add a constituent** (`create_constituent`): first and last name, with an email address, a phone number, a street
  address and an outside id when given.
- **Find gifts** (`find_gifts`): by `date_from`/`date_to` (the gift's date), `created_from`/`updated_from` (when it was
  entered or changed), `gift_amount=gte|100`, `funds=in|12`, `campaigns=...`, `appeals=...`, `gift_types=in|1`, ...;
  each with the donor's name and email addresses; up to 1,000.
- **Get a gift** (`get_gift`): the donor's id, `received_amount`, `received_date`, `deductible_amount`, type, fund,
  campaign, appeal, payment type and note.
- **Add a gift** (`create_gift`): for a donor, with amount, date, type (`Gift` unless given), fund, campaign, appeal,
  payment type and an outside id, by LGL's names.

## Triggers

- **A new gift** (`new_gift`): LGL sends no webhooks, so new gifts are asked for every five minutes (those entered in
  the two days before each poll, newest first; each runs once). The run's value is the gift with the donor's
  `first_name`, `last_name`, `org_name` and `email_addresses`.

## Not done

- Updating and deleting records, appeals and appeal requests, events and invitations, memberships, notes, groups,
  relationships, volunteer time and custom fields.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a donor found by email, read and
added, gifts found over two pages, read and entered, a search term refused in LGL's words, and new gifts asked for.

```sh
openduct app check apps/little_green_light --bar 80
openduct app test apps/little_green_light
```
