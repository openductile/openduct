# Vero

Customer messaging in [Vero](https://www.getvero.com): telling Vero who your users are and what they did, so its
campaigns can write to them; and reading and preparing its broadcasts, journeys and subscription topics.

Hosts, paths and fields come from Vero's own API reference, <https://help.getvero.com/api-reference/overview>: the
Track REST API 2.0.0 as its pages give it, and the Campaigns API's description,
<https://help.getvero.com/api-reference/campaigns-v2/campaigns-v2.yaml> (Vero Open API v2 2.0.0); read 2026-11-28.
Neither states a licence, so their wording is not reused: the labels and descriptions here are our own. Written by
hand.

## Signing in

Vero has two APIs with a key each; a credential holds one of them.

- **A tracking API key** (`vero`), for users, tags and events: in Vero, **Settings → Project → API Keys → Tracking
  Keys** (in Vero 1.0, **Settings**, Track API Keys, where it is called an auth token). Vero takes it as `auth_token`
  in each request's body.
- **A Campaigns API key** (`vero_campaigns`), for broadcasts, journeys, topics and preference center links:
  **Settings → Project → API Keys → Campaign API**. It goes in the `Authorization` header. Vero's Campaigns API is in
  public preview: Vero gives access on request, through its support.

## Actions

With the tracking key:

- **Add or update a user** (`identify_user`), **Track an event** (`track_event`), **Add or remove a user's tags**
  (`edit_tags`), **Unsubscribe a user** (`unsubscribe_user`), **Resubscribe a user** (`resubscribe_user`), **Change a
  user's id** (`change_user_id`), **Delete a user** (`delete_user`).

With the Campaigns key:

- Broadcasts: **List broadcasts** (`list_broadcasts`), **Look up a broadcast** (`get_broadcast`), **Create a
  broadcast draft** (`create_broadcast`), **Rename or relabel a broadcast** (`update_broadcast`), **List a
  broadcast's messages** (`list_broadcast_messages`).
- Journeys: **List journeys** (`list_journeys`), **Look up a journey** (`get_journey`).
- Topics: **List subscription topics** (`list_topics`), **Look up a subscription topic** (`get_topic`), **Create a
  subscription topic** (`create_topic`), **Change a subscription topic** (`update_topic`).
- **Get a user's preference center link** (`get_preference_center_url`).

## Not done

- A broadcast's audience and time: the Campaigns API refuses them for now; they are set in Vero.
- Making and editing journeys and their steps, further messages of a broadcast, and a message's contents by language.
- Vero's own webhooks (sent, opened, clicked, unsubscribed, user created...) are set up in Vero's pages
  (**Settings → Project → Reporting Webhooks**), and its pages on them name no signature, secret or header a
  delivery could be checked by; the Campaigns API's lists are of campaigns, not of what happened. So there is no
  trigger.
- `openduct app check` says the `vero` sign-in "signs in with nothing": the key is not on the sign-in but in each
  action's body, where Vero takes it.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the reference's requests and answers (`tests/`), with made-up people on reserved domains.
The Track API's refusal is recorded in the words its reference gives ("Invalid authentication: You must provide a valid
auth_token to access this resource."); the Campaigns API's description gives a refusal's status and shape and no
wording, so that recording holds the status (422) alone.

```sh
openduct app check apps/vero
openduct app test apps/vero
```
