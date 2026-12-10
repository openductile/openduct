# Google Chat

Messages, thread replies and cards in [Google Chat](https://chat.google.com) spaces.

## Signing in

- **A webhook** (a Google Chat webhook credential): in the space, **Apps & integrations → Webhooks → Add webhook**;
  copy its address. It posts to that space.
- **A person's sign-in** (a Google Chat credential): whoever adds the credential makes an OAuth client at Google (as
  for Gmail: an OAuth client of the Google Cloud project with the Chat API turned on, the redirect URI shown in the
  credential's form, and the scope `https://www.googleapis.com/auth/chat.messages.create`), types its Client ID and
  Client secret into the credential, and presses **Connect**. It posts as that person to any space they are in
  (`space`: `spaces/AAAA`).
- **A person's sign-in, to make spaces too** (`google_chat_spaces`): the same, with the scope
  `https://www.googleapis.com/auth/chat.spaces.create` as well; it can do all a person's sign-in does and make spaces.

## Actions

- **Post a message** (`send`).
- **Make a space with its members** (`setup_space`, signed in to make spaces): a named space, the people given added
  by their email (up to 49) and the person signed in; the same key gives back the space made the first time. Tested
  with recorded exchanges only (added 2026-12-04).
- **Reply in a thread** (`reply_in_thread`): by a thread key of your own (`order-A-100`: the first message with it
  starts the thread) or by the thread's name; a thread not found starts a new one
  (`messageReplyOption=REPLY_MESSAGE_FALLBACK_TO_NEW_THREAD`).
- **Post a card** (`send_card`): a card's JSON (`header`, `sections`, `widgets`) as `cardsV2`, with text above it, in a
  thread when a key is given. Google's guide for creating messages says a person's sign-in may send cards; its API
  reference speaks of text alone for that sign-in.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) from Google's documented requests and answers, and OpenDuct's own workflow and alert
tests.
