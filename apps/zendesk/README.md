# Zendesk

Support tickets in [Zendesk](https://www.zendesk.com): opened, answered and read.

## Signing in

Two ways, both giving the account's name (`mycompany` of `mycompany.zendesk.com`):

- **An API token** (a Zendesk credential): in Zendesk's Admin Center, **Apps and integrations → APIs → API tokens**,
  turn on token access and add one; give it with an agent's email.
- **An OAuth client** (a Zendesk client credential): **Apps and integrations → APIs → OAuth clients → Add OAuth
  client**, a confidential client; give its unique identifier and secret. OpenDuct asks Zendesk for a token as it
  needs one, acting as the admin who made the client.

## Actions

- **Open a ticket** (`open_ticket`): subject, what it is about, for whom, how urgent, its tags (added 2026-12-03).
- **Answer a ticket** (`answer_ticket`): to the customer or as a note, and its new status.
- **Give a ticket to a group** (`set_ticket_group`): by the group's id.
- **List groups** (`list_groups`): the groups of agents, with their ids; every page.
- **List tickets** (`list_tickets`): every page.
- **Search the help centre** (`search_articles`): published articles that match words, best first, with their text and address.
- **Search a custom object's records** (`search_records`): records of a custom object - product registrations, assets,
  contracts - by words in their text fields, such as a serial number. Tested with a recorded exchange only (added
  2026-12-03).
- **Look up a user** (`get_user`): one user by id - a ticket's requester - with their email address and details.
  Tested with a recorded exchange only (added 2026-12-03).
- **Find a user** (`find_user`): customers or agents by email address, name or phone, with their details, tags and
  user fields. Tested with a recorded exchange only (added 2026-12-03).
- **Search tickets** (`search_tickets`): as Zendesk's search finds them (`status:solved solved>2026-11-01`), every page.
- **List a ticket's comments** (`list_comments`): who wrote each, whether it was public, and its text.
- **Add a help centre article** (`create_article`): in a section, as a draft unless said.

## Triggers

- **A new ticket** (`new_ticket`) and **A ticket changed** (`updated_ticket`), asked every 5 minutes.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges from Zendesk's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.

Give a ticket to a group and List groups were added on 2026-11-28 from Zendesk's API description
(<https://developer.zendesk.com/zendesk/oas.yaml>, read that day; the reference:
<https://developer.zendesk.com/api-reference/ticketing/groups/groups/>) with recorded exchanges only.
