# Keycloak

Users of a [Keycloak](https://www.keycloak.org) realm - their sign-ups, accounts and sessions - through Keycloak's
admin REST API, on a Keycloak of your own.

## Source

Written by hand from Keycloak's Admin REST API reference, <https://www.keycloak.org/docs-api/latest/rest-api/>, read
on 2026-12-04 (Events, Users: get, update, logout, execute-actions-email, delete) and its OpenID Connect token
endpoint (`/realms/<realm>/protocol/openid-connect/token`). Labels and descriptions are our own words.

## Signing in

- **A client's id and secret** (`keycloak`): Keycloak's address, the realm's name, and a client of that realm made
  for OpenDuct with *Client authentication* and *Service accounts* on. Give its service account the roles
  `manage-users` and `view-events` of the client `realm-management` (Service account roles tab).
- Each action first asks the realm's token endpoint for a token with the client's id and secret (the client
  credentials grant), then makes its request with that token: two requests (four for `set_enabled`). A Keycloak of
  your own has an address no list of hosts could name ahead, so the token is asked for this way rather than by a
  sign-in of its own.

## Actions

- **List sign-in events** (`list_events`): the realm's saved user events, newest first - sign-ups (`REGISTER`),
  sign-ins, errors - of a type, since a time, for a user. *Save events* must be on for the realm (Realm settings →
  Events), with the types you want among the saved ones.
- **Look up a user** (`get_user`).
- **Turn an account on or off** (`set_enabled`): reads the user, sends it back with `enabled` changed - the rest as
  it was - and gives the user as it now is.
- **Sign a user out everywhere** (`sign_out_user`): ends every session of the user.
- **Email a user a link to do something** (`send_actions_email`): Keycloak's own email with a link to verify the
  address, set a password or set up two-step sign-in, and back to a client's address; the realm's email settings
  must be filled in.
- **Delete a user** (`delete_user`).

## Not done

Triggers (Keycloak sends no webhooks; a workflow asks `list_events` on a schedule), roles, groups, clients,
identity providers, and admin events.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action and two refusals, with made-up data.
