# Pushbullet

Notes and links pushed to a person's phones and computers through [Pushbullet](https://www.pushbullet.com), to a
channel's subscribers or to an e-mail address - and text messages sent from their Android phone.

Written by hand from Pushbullet's API documentation: <https://docs.pushbullet.com/> (fetched 2026-11-28; the
documentation carries no open licence, so labels and descriptions are our own words).

## Signing in

- **An access token** (`pushbullet`): in Pushbullet, **Settings → Account → Create Access Token**. It goes in the
  `Access-Token` header, as the documentation says, and has full access to the account.

## Actions

- **Send a push** (`send_push`, the default): a note, or a link when an address is given - to all the account's
  devices, one device, a person by e-mail, or a channel's subscribers.
- **List pushes** (`list_pushes`), **Dismiss a push** (`dismiss_push`), **Delete a push** (`delete_push`),
  **Delete every push** (`delete_all_pushes`).
- **List devices** (`list_devices`), **Add a device** (`create_device`), **Change a device** (`update_device`),
  **Remove a device** (`delete_device`).
- **List chats** (`list_chats`), **Start a chat** (`create_chat`), **Remove a chat** (`delete_chat`).
- **List subscriptions** (`list_subscriptions`), **Subscribe to a channel** (`subscribe_channel`), **Unsubscribe
  from a channel** (`unsubscribe_channel`), **Look up a channel** (`get_channel_info`).
- **Send a text message** (`send_text`): an SMS from the account's Android phone.
- **Look up the account** (`get_current_user`).

Lists leave deleted items out (`active=true`). Pushbullet lets an account without Pro send 500 pushes a month.

## Triggers

- **A new push** (`new_push`): asks for the pushes every minute and starts a run for each one not seen before.

## Not done

- Files: pushing one needs an upload as a multipart form first.
- Signing in at Pushbullet (OAuth): Pushbullet gives a token that is not renewed; an access token is taken instead.
- The realtime stream (a WebSocket), ephemerals (notification mirroring, copy and paste), and end-to-end
  encryption.
- Making channels, and muting chats and subscriptions.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the documentation's requests and answers (`tests/`), with made-up tokens and people. The
refusal is the documentation's own example of an error.

```sh
openduct app check apps/pushbullet
openduct app test apps/pushbullet
```
