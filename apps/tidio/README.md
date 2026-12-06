# Tidio

Live chat and help desk in [Tidio](https://www.tidio.com): contacts found, read, added and changed, a contact's
conversation read, tickets opened, read, changed and replied to, operators and departments listed, and a run for each
webhook event.

## Source

Written by hand from Tidio's OpenAPI v1 reference, <https://developers.tidio.com/reference> (the OpenAPI definition on
each page), its guides - Authorization, Versioning, Pagination, Errors, Enable Tidio OpenAPI - and the webhook guides
and events reference (<https://developers.tidio.com/docs/webhooks-structure>,
<https://developers.tidio.com/docs/webhooks-signature-verification>, <https://developers.tidio.com/reference/events>),
all read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

**OpenAPI keys**: in Tidio, **Settings** → **Developer** → **OpenAPI** → **Generate API Key**, as the project's owner
or an admin: the client ID (`ci_...`) and client secret (`cs_...`). The OpenAPI is on the Plus and Premium plans.
**Webhooks' signing secret** (only for the trigger): from **Settings** → **Developer** → **Webhooks**.

## Actions

- **Find contacts** (`find_contacts`), **Get a contact** (`get_contact`), **Add a contact** (`add_contact`) and
  **Change a contact** (`update_contact`): name, email, phone, newsletter consent and properties (given by name; a
  property must first be made in **Settings** → **Fields**).
- **Get a contact's conversation** (`get_messages`): the chat's messages, by the contact, an operator or a bot.
- **Open a ticket** (`create_ticket`), **Get a ticket** (`get_ticket`), **Change a ticket** (`update_ticket`) and
  **Reply to a ticket** (`reply_to_ticket`, as an operator, or as an internal note).
- **List operators** (`list_operators`) and **List departments** (`list_departments`).

## Triggers

- **A Tidio event** (`event`): set up in **Settings** → **Developer** → **Webhooks** → **Add webhook**, with this
  workflow's address and the events to send. Each delivery's `x-tidio-signature` (`t=<time>,s=<HMAC-SHA256 of
  "<body>_<time>">`, one `s` for each secret) is checked. Changes made through the API send no events.

A chat in Tidio's widget can also ask an OpenDuct chat workflow directly: a Flow's **API call** action can send the
visitor's words and contact properties to the workflow's chat address and show its answer.

## Not done

- Batch contact changes, deleting contacts and tickets, viewed pages, contact property definitions, ticket tags and
  custom fields, Lyro's data sources and products, the Help Center, and the Analytics API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - contacts found (by email and over
two pages), read, added and changed, a conversation read, a ticket opened, read, solved and given an internal note,
operators and departments listed, a refusal in Tidio's words, a ticket event signed with two secrets, a forged one
refused, and a topic not asked for.

```sh
openduct app check apps/tidio --bar 80
openduct app test apps/tidio
```
