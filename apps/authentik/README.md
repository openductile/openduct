# authentik

Your own [authentik](https://goauthentik.io)'s sign-ins and other events - who, from which address and country, with
what - its users found, read and turned off or on, and a run for each new sign-in, failed sign-in or other event. The
app talks to your authentik at the address you give.

## Source

Written by hand from authentik's API description, <https://github.com/goauthentik/authentik/blob/main/schema.yml>,
with <https://docs.goauthentik.io/docs/sys-mgmt/events/event-actions>, <https://docs.goauthentik.io/docs/sys-mgmt/ops/geoip>
and the GeoIP context processor's source (`authentik/events/context_processors/geoip.py`, for `context.geo`), read on
2026-12-04: the bearer API token; `/api/v3`; `GET /events/events/`; `GET /core/users/` and `/core/users/{id}/`;
`PATCH /core/users/{id}/`; page numbers (`pagination.next`, 0 at the end); refusals as `{detail}`. Labels and
descriptions are our own words.

## Signing in

**Your authentik's address and an API token**: the address people sign in at (such as `https://auth.home.example`),
and a token made in the admin interface, **Directory** → **Tokens and App passwords** → **Create**, intent **API**,
for a user allowed to read events and users (and change users, to turn them off). It is sent as a bearer token.

## Actions

- **Find events** (`list_events`): newest first, of a kind (`login`, `login_failed`, `logout`, `password_set`,
  `user_write`, `model_updated`, `suspicious_request`...), of a user or from an address. Each has `pk`, `user` (`pk`,
  `username`, `email`), `action`, `client_ip`, `created` and `context` - with `geo` (`country` as a two-letter code,
  `city`, `continent`) when authentik's GeoIP is on, and for a sign-in `auth_method`. Every page, up to 500.
- **Find users** (`list_users`) and **Get a user** (`get_user`): by words, username, email or being active; each with
  `pk`, `name`, `email`, `is_active`, `last_login`, `groups` and `attributes`.
- **Turn a user off or on** (`set_user_active`): an inactive user cannot sign in; their account is kept.

## Triggers

- **A new event** (`event`): each new event of a kind - a sign-in when none is named - asked for every minute. The
  first poll only notes what is there.

## Not done

- authentik's notification transports (webhooks): their default body carries the notification's text, not the
  event, and is not signed; the trigger asks instead.
- Groups, applications, providers, flows and policies, and adding or deleting users.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a user's failed sign-ins over two
pages, users found by a word, a user by id, a user turned off, a token that expired, and a poll that runs a new sign-in
and passes one seen before.

```sh
openduct app check apps/authentik --bar 80
openduct app test apps/authentik
```
