# Drift

Chat conversations, contacts and accounts in [Drift](https://www.salesloft.com/platform/drift): conversations read and answered, contacts found, added and changed, and workflows started by a new chat message, a new conversation or a visitor who gives an email.

Written by hand from Drift's developer documentation, <https://devdocs.drift.com/docs> (read on 2026-11-28): Drift publishes no API description file, and the documentation names no licence, so every label and description here is in our own words.

## Signing in

- **An access token of your own Drift app** (`drift`): at <https://dev.drift.com/apps>, create an app, give it the scopes the actions need (`contact_read`, `contact_write`, `conversation_read`, `conversation_write`, and those for users and accounts), then **Install App to Drift**: Drift shows an access token that does not expire. For triggers, also give the app's **verification token** (App Credentials).
- **Sign in with Drift** (`drift_oauth`): a sign-in at Drift (OAuth 2.0), for an app others install. Once for the installation, its admin creates an app at <https://dev.drift.com/apps>, sets its redirect URL (OAuth & Scopes) to the callback address shown under **Settings → App sign-ins**, picks its scopes there (Drift takes none in the sign-in address), and enters the client id and secret. Each workspace then connects its own Drift account under Credentials. Triggers need the first sign-in: the verification token is a field of it.

## Good to know

- A changed scope needs a new token: Drift binds a token to the scopes the app had when it was made.
- A contact's fields are *attributes*; **Change a contact** sets any, and adds one Drift does not have yet.
- Times are in milliseconds since 1970, as Drift keeps them.
- **List conversations** is on Drift's other host (`api.drift.com`), as its documentation says; the rest is on `driftapi.com`.

## Actions

- **Look up a contact** (`get_contact`): One contact, by id: its email, name and every other attribute.
- **Find contacts by email** (`find_contacts`): The contacts with this email (more than one may share it).
- **Add a contact** (`create_contact`): A new contact, by email, with a name and a phone (Change a contact sets other attributes). Drift refuses an email it has, unless an id of your own is given.
- **Change a contact** (`update_contact`): Changes the attributes given of a contact; the others stay. An attribute Drift does not have yet is added.
- **Delete a contact** (`delete_contact`): Takes a contact out of your Drift contacts (not the full removal privacy law asks for, which Drift does apart).
- **Add an event to a contact's timeline** (`add_timeline_event`): Notes something that happened - an order, a sign-up - on a contact's timeline in Drift.
- **List conversations** (`list_conversations`): Conversations, all of them or the open, closed or pending ones; every page.
- **Look up a conversation** (`get_conversation`): One conversation, by id: its status, contact, the users in it and its tags.
- **List a conversation's messages** (`list_messages`): Every message of a conversation, the first first; every page.
- **Send a message** (`send_message`): A message in a conversation, to the visitor - or a private note only your team sees.
- **Start a conversation** (`create_conversation`): A new conversation with the person of an email, with a first message - a chat begun elsewhere, carried on in Drift.
- **List users** (`list_users`): Your team's Drift users, with their ids.
- **List accounts** (`list_accounts`): The accounts (companies) in Drift; every page.
- **Add an account** (`create_account`): A new account (company), owned by a user, with its domain and properties of your own.

## Triggers

- **A new chat message** (`new_message`): Each message in any conversation - a visitor's, a teammate's or a bot's - as Drift sends it.
- **A new conversation** (`new_conversation`): Each conversation a visitor starts (not those a bot starts), as Drift sends it.
- **A visitor gave an email** (`contact_identified`): Each contact who gives an email in chat, as Drift sends it: a new lead.

Drift sends every event the app subscribes to to one address: a trigger runs for its own kind and answers the others. One Drift app has one request URL, so one workflow per app takes its events (another app for another workflow).

## Not done

- Registering the webhook: Drift has no call for it; it is set once in the app's pages at dev.drift.com (the trigger says how).
- Drift puts no signature on what it sends: a trigger checks the app's verification token, which Drift puts in a header of each delivery.
- Transcripts and attachments, meetings, playbooks, teams, changing and removing accounts and users, privacy (GDPR) requests, the SCIM API, bulk reports.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Drift documents it.

```sh
openduct app check apps/drift --bar 80
openduct app test apps/drift
```
