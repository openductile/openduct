# Chatwoot

[Chatwoot](https://www.chatwoot.com), the open-source customer support inbox, on Chatwoot Cloud or your own server:
contacts found and added, conversations opened, answered, assigned and resolved, and a run for each new message or
conversation.

## Source

Written by hand from Chatwoot's API reference, <https://developers.chatwoot.com/api-reference/introduction> (the
OpenAPI description in chatwoot/chatwoot, `swagger/swagger.json`), read on 2026-12-04: sign-in, contacts,
conversations, messages, status, assignments and webhooks with their signature. What the answers hold and how
refusals look are from Chatwoot's code (`app/views/api/v1`, `request_exception_handler.rb`); the webhook events from
<https://www.chatwoot.com/hc/user-guide/articles/1677693021-how-to-use-webhooks>. Labels and descriptions are our
own words.

## Signing in

- **Access token**: in Chatwoot, your avatar → **Profile Settings** → **Access Token** (an administrator's, for the
  webhook). It acts as you.
- **Account number**: the number after `/app/accounts/` in Chatwoot's address.
- **Your own Chatwoot** (optional): its address, such as `https://chat.example.com`; app.chatwoot.com when empty.
- Chatwoot 4.19 and later (and Chatwoot Cloud) take the token as a bearer token (**An access token**); earlier
  versions take it in an `api_access_token` header (**sent the older way**), which Chatwoot plans to retire.

## Actions

- **Find contacts** (`search_contacts`): by name, email address, phone number or identifier, each with
  `contact_inboxes` (the inboxes they are reachable in, and their `source_id` there); up to 300.
- **Add a contact** (`create_contact`): in an inbox, with name, email, phone number (`+` and country code),
  identifier and custom attributes; gives the contact and its `source_id` in that inbox.
- **List a contact's conversations** (`list_contact_conversations`).
- **List conversations** (`list_conversations`): open, resolved, pending, snoozed or all; mine, unassigned or
  assigned; of one inbox; with messages holding words. One page, the page given.
- **Open a conversation** (`create_conversation`): with a contact in an API or website inbox, its source id there
  (one is made when empty), status, agent or team. An inbox set to keep one conversation per contact gives the one
  already there. The conversation's `id` is its number, as in its address.
- **Add a message** (`create_message`): a reply (`outgoing`), a message from the contact (`incoming`, in an API
  inbox), or a private note.
- **Resolve, reopen or snooze a conversation** (`set_status`).
- **Assign a conversation** (`assign_conversation`): to an agent, or to a team.

## Triggers

- **A new message or conversation** (`event`): each event of the account, by default `message_created` (others when
  named: `conversation_created`, `conversation_status_changed`, `conversation_updated`, `message_updated`,
  `contact_created`, `contact_updated`...). A message has `content`, `message_type` (`incoming` from the contact,
  `outgoing` from an agent or bot), `private`, `sender`, `conversation` and `inbox`. Turning the workflow on adds a
  webhook to the account (**Settings** → **Integrations** → **Webhooks**) and keeps the secret Chatwoot makes for it;
  each delivery's `X-Chatwoot-Signature` is checked over its time and body, and one that does not match runs
  nothing. Turning the workflow off removes the webhook. A Chatwoot too old to sign its webhooks has its deliveries
  refused.

## Not done

- Agents, teams and inboxes managed, labels, custom attributes, canned responses, reports, the help center, and the
  public client API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up contacts - a contact found by phone, one
added, their conversations, the unassigned ones on a Chatwoot of one's own, a conversation opened, a message added, one
resolved and one given to a team, the older header, a conversation not found, a signed message, a forged one, and the
webhook added and removed.

```sh
openduct app check apps/chatwoot --bar 80
openduct app test apps/chatwoot
```
