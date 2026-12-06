# Freshservice

IT tickets in [Freshservice](https://www.freshworks.com/freshservice/): read, found by a filter, given a category and
a priority, with their conversations and private notes for the agents.

## Source

Written by hand from Freshservice's API reference, <https://api.freshservice.com/>, read on 2026-12-04: the API key as
the user name of basic sign-in (with `X` as the password); View a Ticket, Filter Tickets (the query format, 30 a page,
`page`), Update a Ticket (the status and priority values), List all Conversations of a Ticket, Create a Note (private
by default) and the `{description, errors}` refusals. Labels and descriptions are our own words.

## Signing in

**An API key**: in Freshservice, your profile picture → **Profile Settings** → **Your API Key**. Give the service
desk's name too, as in `mycompany.freshservice.com`. The app does what that agent may do.

## Actions

- **Get a ticket** (`get_ticket`): its subject, text, category, priority (1 low to 4 urgent), status (2 open, 3
  pending, 4 resolved, 5 closed), group, agent and dates.
- **Find tickets** (`filter_tickets`): those matching a query in Freshservice's form (`status:4 AND
  updated_at:>'2026-09-01'`, text in single quotes); every page of 30, up to 300.
- **Change a ticket** (`update_ticket`): its category, sub-category, priority, status, group or agent.
- **A ticket's conversations** (`list_conversations`): every reply and note, with whether it is private.
- **Add a note to a ticket** (`add_note`): private to agents unless `public` is true.

## Starting a workflow from Freshservice

Freshservice calls a workflow from its **Workflow Automator**: an event (*Ticket is raised*), and the action
**Trigger Webhook** - POST, this workflow's address, a header `Authorization: Bearer <the workflow's token>`, and a
JSON body such as `{"ticket_id": "{{ticket.id}}"}` - the ticket's placeholder, which may come as `#INC-506`; a
workflow keeps its digits (506) to read the ticket.

## Not done

- Opening tickets, replies to requesters, attachments; problems, changes, assets and service requests.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a ticket read, solved tickets over
two pages, a ticket categorised, a solved ticket's conversations, a private note, and a refusal field by field.

```sh
openduct app check apps/freshservice --bar 80
openduct app test apps/freshservice
```
