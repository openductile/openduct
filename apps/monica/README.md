# Monica

[Monica](https://www.monicahq.com), the personal CRM for friends and family: your vaults, the people in them with
their next birthday and age, one person read, and people added.

## Source

Written by hand from Monica's API documentation, <https://my.monicahq.com/docs/api/introduction>, read on
2026-12-04: the authentication guide, pagination, errors, and List vaults, List contacts, Get a contact and Create a
contact. Labels and descriptions are our own words.

## Signing in

- **API key**: in Monica, **Settings** → **Security** → **API keys** → create one. It acts as you, with your own
  access, and is sent as a bearer token. Monica suggests one key per integration.
- **Your own Monica** (optional): its address, such as `https://monica.example.com`, for a Monica you run yourself.
  The API described here is Monica 6's (the one my.monicahq.com runs); Monica 4 has an older, different API, which
  this app does not cover.

## Actions

- **List vaults** (`list_vaults`): each vault's `id`, `slug`, `name`, `contact_count` and whether it `is_default` -
  the vault the other actions ask for.
- **List people** (`list_contacts`): the people of a vault - all, or favourites, or matching a search - each with
  `name`, `first_name`, `last_name`, `nickname`, `age`, `next_birthday_on` (the next birthday as `YYYY-MM-DD`, today
  on the day itself, in your own time zone; null when the birthday or its month is unknown) and `link` (their page
  in Monica). Archived and partial people are not listed. Every page, up to 2,000.
- **Get a person** (`get_contact`).
- **Add a person** (`create_contact`): first name (the only one needed), last name, nickname, favourite.

Monica allows 60 requests a minute for each user.

## Not done

- Life events, reminders, notes, relationships, groups, possessions and knowledge notes; changing or removing people.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up people - the vaults, a vault's people
with their birthdays, one person read on a Monica of one's own, one added, and a vault not found.

```sh
openduct app check apps/monica --bar 80
openduct app test apps/monica
```
