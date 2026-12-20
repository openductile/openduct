# Breezeway

Property care with [Breezeway](https://www.breezeway.io): properties listed, and cleaning, inspection and
maintenance tasks created and read.

## Source

Written by hand from Breezeway's developer documentation, read on 2026-12-19: Authentication at
<https://developer.breezeway.io/docs/authentication>, and the reference pages List properties
(<https://developer.breezeway.io/reference/list-properties>), Create task
(<https://developer.breezeway.io/reference/create-task>) and Retrieve task
(<https://developer.breezeway.io/reference/retrieve-task>), each with its OpenAPI definition. Labels and
descriptions are our own words.

## Signing in

A **client ID** and **client secret**, which Breezeway provisions on request (see "Obtaining credentials" in its
documentation). They are traded for an access token, good for 24 hours, sent as `Authorization: JWT ...`.
Breezeway's token address takes one request a minute, so the token is kept and asked for again only as it runs
out.

## Actions

- **List properties** (`list_properties`): every page, 100 at a time; `status` is `active`, `inactive` or
  `pending_delete`. What Check asks.
- **Create a task** (`create_task`): `name` is required, and the property - by its Breezeway id (`home_id`) or
  its id in the booking system (`reference_property_id`); without either the step stops before anything is sent.
  The default action.
- **Read a task** (`get_task`): its status (`type_task_status`), schedule, who has it and its report's address.

## Limits

- The reference shows no words for a refusal (its 422 example is an empty record), so a refused step says the
  status and whatever words the answer holds.
- Listing, changing and closing tasks, reservations, people, supplies, property tags and contacts, and webhooks
  are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (properties over two pages), a task stopped for want of a property,
and a refusal (422 with an empty record, as the reference shows it), with made-up data shaped as the reference's
examples and a token already in hand.

```sh
openduct app check apps/breezeway --bar 80
openduct app test apps/breezeway
```
