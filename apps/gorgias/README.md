# Gorgias

E-commerce helpdesk in [Gorgias](https://www.gorgias.com): support tickets listed, looked up and made, replies and
internal notes added, and customers found and added.

## Source

Written by hand from Gorgias's REST API reference, read on 2026-12-19: Introduction at
<https://developers.gorgias.com/reference/introduction>, Authentication, Pagination and Errors beside it, and the
pages of List tickets, Retrieve a ticket, Create a ticket, Create a message, List customers and Create a customer
(each with its OpenAPI definition, "Gorgias REST API" 1.0.0); and the guides
<https://developers.gorgias.com/docs/create-a-ticket-using-api> and
<https://developers.gorgias.com/docs/create-a-new-message-in-ticket-via-api>. Labels and descriptions are our own
words.

## Signing in

- **Account name**: `acme` for `acme.gorgias.com`.
- **Email** and **API key**: in Gorgias, under Settings, REST API. They are sent as HTTP basic authentication, the
  email address as the user name and the key as the password. What the key may do follows the user's role.

## Actions

Lists follow Gorgias's cursor, 100 a page, up to 1,000 records.

- **List tickets** (`list_tickets`): all, one customer's (`customer_id`), a view's (`view_id`), or one by its
  `external_id`; newest first unless `order_by` says. Gorgias's list takes no status or assignee: make a view in
  Gorgias for those and give its id. The default action, and what Check asks.
- **Look up a ticket** (`get_ticket`): with its messages.
- **Create a ticket** (`create_ticket`): on the API channel, its first message from the customer
  (`customer_email`, `message_body`). Gorgias's auto-reply rules do not run for such a ticket, and its rules on
  words in a message read `message_text`.
- **Add a message to a ticket** (`add_message`): from an agent - you, unless `sender_email` names another user.
  - A reply by email needs `to` (the customer's address) and `from_address`, which must be an address of an
    email integration connected to Gorgias; without both the step stops before anything is sent.
  - `internal: true` makes it an internal note: nothing goes to the customer.
  - Another `channel` (chat, sms, ...) is sent as given; what each needs is in Gorgias's guides.
- **Find customers** (`list_customers`): by `email`, `name` or `external_id`.
- **Add a customer** (`create_customer`): with an email address (their preferred channel), and a phone number.

## Limits

- Changing or closing a ticket, tags, custom fields, attachments, macros, views, satisfaction surveys, users and
  webhooks (Gorgias's HTTP integrations) are not done.
- The reference gives the list of customers two ways - `{data, meta}` on its Pagination page, a bare list in the
  operation's own schema. Both are read; only the first can have a next page.
- Signing in through a public app (OAuth 2.0) is not done: this is the private app's key.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds a recording for each action (tickets over two pages by the cursor; a reply and an internal note;
customers in both shapes the reference gives), a reply stopped before it is sent, and a refusal (412, the
reference's own example), with made-up data shaped as the reference's schemas and examples.

```sh
openduct app check apps/gorgias --bar 80
openduct app test apps/gorgias
```
