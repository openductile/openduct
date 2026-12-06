# Appwrite

The users of an [Appwrite](https://appwrite.io) project, on Appwrite Cloud or your own server: look one up, find
them, set their labels, and start a workflow when someone signs up.

## Source

Written by hand from Appwrite's server API description (<https://github.com/appwrite/specs>,
`specs/latest/open-api3-latest.json`, version 2.7.2, read 2026-12-04) and its
[webhooks](https://appwrite.io/docs/advanced/platform/webhooks) page. Labels and descriptions are our own words.

## Signing in

A credential holds the API endpoint with `/v1` (on Appwrite Cloud the project's regional one, such as
`https://fra.cloud.appwrite.io/v1`; or your own server's), the project's ID, and an API key made in the Console
(**API keys** in the project's side menu, **Create API key**) with the `users.read` and `users.write` scopes. They are
sent as the `X-Appwrite-Project` and `X-Appwrite-Key` headers. A server on your own network is reached only when
OpenDuct is started with `--allow-private-network`.

## Actions

- **Look up a user** (`get_user`): by ID - name, email, phone, labels, preferences, status, sign-up time.
- **Find users** (`find_users`): those whose name, email, phone or ID holds the words given; every one when none.
- **Set a user's labels** (`set_labels`): replaces the user's labels - send the ones to keep with the new one.

## Triggers

- **A new user** (`new_user`): each user created in the project, as Appwrite sends it - the user, as the API gives
  one. Appwrite's webhooks are set up in the Console: the project's **Settings → Webhooks → Create webhook**, the
  workflow's address as the URL and the event `users.*.create`; its signature key goes in the credential's
  `webhook_secret`. Each delivery is checked: HMAC-SHA1, Base64, over the address followed by the body
  (`X-Appwrite-Webhook-Signature`); one that does not match is refused.

## Not done

- Creating, deleting and blocking users, sessions, teams, databases, storage and functions.
- Preferences: Appwrite's update replaces them all, so it is left out rather than risk wiping a user's own.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): made-up values in the shape Appwrite's API description and
webhook page give.

```sh
openduct app check apps/appwrite --bar 80
openduct app test apps/appwrite
```
