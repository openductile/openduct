# listmonk

Your own [listmonk](https://listmonk.app), the self-hosted newsletter and mailing list manager: lists, subscribers
found by email address or a query, added (with the double opt-in email for lists that ask for it), changed, moved
between lists, and sent the opt-in email again.

## Source

Written by hand from listmonk's API documentation, <https://listmonk.app/docs/apis/apis/>,
<https://listmonk.app/docs/apis/subscribers/> and <https://listmonk.app/docs/apis/lists/> (the pages in
knadh/listmonk, `docs/docs/content/apis`), read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

- **Address**: your listmonk's, such as `https://news.example.com`.
- **API user and token**: in listmonk, **Admin** → **Users** → **New**, of type *API*, with a role allowed to read
  lists and to read and manage subscribers (and the lists it should reach). Sent as `Authorization: token user:token`.

## Actions

- **List lists** (`list_lists`): each list's `id`, `name`, `type`, `optin` (`single` or `double`), `status`, `tags`
  and `subscriber_count`.
- **Find subscribers** (`find_subscribers`): by email address (any case, spaces trimmed), or by a listmonk query - an
  SQL expression over `subscribers`, such as `subscribers.attribs->>'city' = 'Berlin'` - or on a list, of a
  subscription status; each with their `lists` and each one's `subscription_status`. Up to 1,000.
- **Get a subscriber** (`get_subscriber`).
- **Add a subscriber** (`add_subscriber`): on the lists given; a double opt-in list sends its confirmation email,
  unless `preconfirm` marks the subscriptions confirmed. An address already there is refused with *E-mail already
  exists.*
- **Change a subscriber** (`update_subscriber`): email, name, status (`enabled`, `disabled`, `blocklisted`) or
  attributes (merged with theirs); their lists stay.
- **Add to or remove from lists** (`change_lists`): `add` (as `confirmed`, `unconfirmed` or `unsubscribed`),
  `remove` or `unsubscribe`.
- **Send the opt-in email** (`send_optin`): for their unconfirmed double opt-in lists.

## Not done

- Campaigns, templates, transactional messages, imports, bounces and settings. listmonk sends no webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up subscribers - the lists, a subscriber
found by email address, one read, one added to a double opt-in list, one changed, one added to another list, the opt-in
email sent, and an address already there.

```sh
openduct app check apps/listmonk --bar 80
openduct app test apps/listmonk
```
