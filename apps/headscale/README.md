# Headscale

Your own [Headscale](https://headscale.net)'s devices (nodes) and users: devices listed, read, registered by their
Auth ID or turned away, signed out and removed; users listed; pre-auth keys made; and a run for each device that
joins. The app talks to your Headscale at the address you give.

## Source

Written by hand from Headscale's API description, `gen/openapiv2/headscale/v1/headscale.swagger.json` in
<https://github.com/juanfont/headscale> (v0.29.8), with <https://headscale.net/stable/ref/api/> and
<https://headscale.net/stable/ref/registration/>, read on 2026-12-04: the API key as a bearer token; `/api/v1`; `GET
/node`, `GET` and `DELETE /node/{id}`, `POST /node/{id}/expire`; `POST /auth/register` and `/auth/reject`; `GET
/user`; `POST /preauthkey`; refusals as `{code, message}`. Labels and descriptions are our own words.

## Signing in

**Your Headscale's address and an API key**: the address the devices use as their login server (such as
`https://headscale.home.example`), and a key made on the server with `headscale apikeys create` (shown once). It is
sent as a bearer token.

## Actions

- **List devices** (`list_nodes`), of every user or one, and **Get a device** (`get_node`): `id`, `name`, `user`,
  `ipAddresses`, `tags`, `online`, `lastSeen`, `expiry`, `registerMethod` and routes.
- **Register a waiting device** (`register_device`): a device running `tailscale up --login-server ...` shows a page
  with its Auth ID; this lets it in as the user's (or tagged, when the user may own its tags).
- **Turn away a waiting device** (`reject_device`), by the same Auth ID.
- **Sign a device out** (`expire_node`) and **Remove a device** (`delete_node`).
- **List users** (`list_users`), all or by name or email.
- **Make a pre-auth key** (`create_preauth_key`): for a user's id, used once or again, ephemeral, until a time, with
  tags.

## Triggers

- **A device joins** (`new_node`): each device that is new in the list, asked for every two minutes, for every user or
  one. The first poll only notes what is there. Headscale tells no one of a device waiting for approval: the
  person gives its Auth ID (from its sign-in page) to a form, which then registers or turns it away.

## Not done

- The policy (ACLs), routes, tags, renaming, API keys, and users made or deleted.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a user's devices, a device by id,
a waiting device registered and one turned away, a device signed out and one removed, the users, a pre-auth key for a
tagged server, an API key that expired, and a poll that runs a device that joined.

```sh
openduct app check apps/headscale --bar 80
openduct app test apps/headscale
```
