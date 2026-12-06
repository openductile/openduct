# Signal

Signal messages through a [signal-cli REST API](https://github.com/bbernhard/signal-cli-rest-api) server of your
own: messages sent from your number to people or to a group, with pictures; the groups listed; and a run for each
message your number gets.

## Source

Written by hand from the server's documentation, read on 2026-12-04: its Swagger reference,
<https://bbernhard.github.io/signal-cli-rest-api/> (`src/docs/swagger.json` in its repository), its README (the
execution modes) and `doc/EXAMPLES.md`. Labels and descriptions are our own words.

## Signing in

- **The server's address** and **the number** registered or linked on it (`+4915100000000`, with its country code).
  Register or link the number in the server first, as its README shows (a QR code to scan from your phone's Signal
  app links it as a second device).
- The server has **no sign-in of its own**: anyone who reaches it can send from your number. Keep it on your own
  network, where OpenDuct reaches it and the internet does not (OpenDuct then needs `--allow-private-network`).

## Actions

- **Send a message** (`send`): to a list of numbers, or to one group by its id (`group....`, from **List groups**) -
  numbers and a group cannot be mixed in one message. With `styled`, `*italic*`, `**bold**`, `~strikethrough~` and
  `` `monospace` `` are shown as such. Pictures or files go as Base64 (`data:image/jpeg;base64,...` names the type).
  Gives `sent`, the message's `timestamp`, and the server's `answers`.
- **List groups** (`list_groups`): each group's `id`, `name`, `description`, `members` and `admins`.
- **Receive new messages** (`receive`): what came to the number since it was last asked, taken off the server's
  queue - each message's `envelope` (sender, time, `dataMessage` with its text and group). In **normal** or
  **native** mode only; in json-rpc mode the server gives messages over a websocket, which this app does not read.

## Triggers

- **A new message** (`new_message`): each text message the number gets, asked for every minute - `from`,
  `from_name`, `timestamp`, `text`, and `group_id` and `group_name` for a group message. Typing notices, receipts and
  messages with no text start nothing. Reading the queue empties it: do not also set the server's
  `AUTO_RECEIVE_SCHEDULE`, and let only one workflow read a number. The first poll only notes what is there.

## Not done

Registering and linking numbers, creating and changing groups, reactions, polls, stickers, contacts, profiles, and
json-rpc mode's websocket.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a message to two numbers, a styled
message with a picture to a group, numbers and a group mixed (refused), the group list, the queue read, and a poll where
one of three envelopes is a text message.

```sh
openduct app check apps/signal --bar 80
openduct app test apps/signal
```
