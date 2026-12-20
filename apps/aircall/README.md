# Aircall

Cloud phone calls and contacts in [Aircall](https://aircall.io): calls listed, searched, looked up and tagged,
contacts found and added, and users and tags listed.

## Source

Written by hand from Aircall's API References (one page, https://developer.aircall.io/api-references/, read
2026-12-19): Basic Auth, Pagination, Errors, and the Call, Tag, Contact and User sections. Labels and descriptions
are our own words.

## Signing in

- **API ID** and **API token**: in the Aircall Dashboard, under Integrations & API, add an API key. The token is
  shown once. They are sent as HTTP basic authentication, the ID as the user name and the token as the password.

## Actions

Every list follows Aircall's `next_page_link`, 50 a page.

- **List calls** (`list_calls`): the newest first unless `order` says `asc`; `from` and `to` are Unix timestamps.
  The default action.
- **Search calls** (`search_calls`): by `direction` (inbound or outbound), `user_id` or `phone_number`.
- **Look up a call** (`get_call`).
- **Tag a call** (`add_tags`): `tags` are tag ids, not names; List tags gives them. Aircall answers with no
  body, so the step gives `{id, tags, tagged}`.
- **List tags** (`list_tags`). What Check asks.
- **Find contacts** (`search_contacts`): by `phone_number` or `email`. Aircall's search takes nothing else: there
  is no search by name.
- **Add a contact** (`create_contact`): `phone_numbers` is required, each `{label, value}`.
- **List users** (`list_users`).

## Limits

- Aircall keeps six months of calls, and gives at most 10,000 calls or contacts through its pages: use `from`
  to go further. A list here reads up to 500 calls a step.
- Contacts made by other integrations are not given by Aircall's API.
- Searching calls by tags, starting or transferring a call, comments, teams, numbers, messages and webhooks are
  not done. Aircall says its first Users API, which List users asks, will be replaced by a second.
- A recording's address works for an hour.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (calls over two pages) and a refusal (422, in the reference's error
shape), with made-up data shaped as the reference's examples.

```sh
openduct app check apps/aircall --bar 80
openduct app test apps/aircall
```
