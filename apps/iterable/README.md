# Iterable

Users, their events, lists and campaigns in [Iterable](https://iterable.com), and emails, text messages and push
notifications sent to one person.

Hosts, paths and fields come from Iterable's own API description, <https://api.iterable.com/api-docs> (Iterable API
1.8, Swagger 2.0; fetched 2026-11-28). It states no licence, so its wording is not reused: the labels and
descriptions here are our own. Written by hand. The vendor's API reference: <https://api.iterable.com/api/docs>.

## Signing in

- **An API key** (`iterable`): a server-side API key of the Iterable project. It goes in the header `Api-Key`.

## Actions

- Users: **Add or change a user** (`update_user`), **Look up a user by email** (`get_user`), **Look up a user by user
  id** (`get_user_by_id`), **Delete a user** (`delete_user`), **Change a user's email** (`update_user_email`), **Set
  what a user is subscribed to** (`update_subscriptions`), **Look up the user fields** (`get_user_fields`), **List the
  messages sent to a user** (`list_sent_messages`), **List a user's events** (`list_user_events`).
- Events: **Record an event** (`track_event`), **Record a purchase** (`track_purchase`).
- Lists: **List the lists** (`list_lists`), **Add a list** (`create_list`), **Delete a list** (`delete_list`), **Count
  a list's users** (`get_list_size`), **Add users to a list** (`subscribe_to_list`), **Take users off a list**
  (`unsubscribe_from_list`).
- Sending to one user, from a triggered campaign made in Iterable: **Send an email to a user** (`send_email`), **Send
  a text message to a user** (`send_sms`), **Send a push notification to a user** (`send_push`).
- Campaigns and journeys: **List campaigns** (`list_campaigns`), **Look up a campaign** (`get_campaign`), **Send a
  campaign to lists** (`trigger_campaign`), **Start a journey for a user** (`trigger_journey`), **List templates**
  (`list_templates`).

Iterable takes most writes in and works on them shortly after: its answer (`code: Success`) says the request was
accepted. An answer with another code fails the step in Iterable's words.

## Not done

- Triggers: Iterable's system webhooks are set up in its own pages and the API description says nothing of how a
  delivery is signed, so none is offered.
- The address of Iterable's European data centre, which the description does not give: the app reaches
  `api.iterable.com` only.
- The users of a list (`/api/lists/getUsers` answers plain text, one email a line), exports, catalogs, experiments,
  snippets, templates' content, in-app, web push, WhatsApp and RCS messages, devices, the bulk operations and the
  GDPR forget operations.
- What an event in **List a user's events** holds beyond its name, time, user and fields: the description gives the
  events as records without naming their fields.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API description's requests and answers (`tests/`), with made-up people on reserved
domains. The words of the recorded refusals are made up in the shape the description gives.

```sh
openduct app check apps/iterable --bar 80
openduct app test apps/iterable
```
