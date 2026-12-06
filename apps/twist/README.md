# Twist

Threads, comments and direct messages in [Twist](https://twist.com): threads started and commented on, messages sent, channels and people found.

Written by hand from Twist's API reference (v3), <https://developer.twist.com/v3/> (read on 2026-11-28): Twist publishes no API description file, and the reference names no licence, so every label and description here is in our own words.

## Signing in

- **An access token of your own Twist integration** (`twist`): in Twist, create a general integration; its OAuth page shows a test token that acts as you. It is sent as `Authorization: Bearer`. Twist means it for trying things out; an integration others use signs in instead.
- **Sign in with Twist** (`twist_oauth`): a sign-in at Twist (OAuth 2.0). Once for the installation, its admin creates a general integration in Twist, sets its OAuth redirect URL to the callback address shown under **Settings → App sign-ins**, and enters the client id and secret there. It asks for the scopes `user:read`, `workspaces:read`, `channels:write`, `threads:write`, `comments:write` and `messages:write`. Each workspace then connects its own Twist account under Credentials.

## Good to know

- Ids are numbers: **List workspaces**, **List channels** and **List a workspace's users** give them.
- Twist takes its inputs as a form, and lists inside it as JSON: the app writes them so.
- A thread or a comment tells the people named in `recipients` - or everyone, when asked.
- Times are in seconds since 1970, as Twist keeps them.

## Actions

- **List workspaces** (`list_workspaces`): The workspaces (teams) you are in, with their ids.
- **List a workspace's users** (`list_users`): A workspace's users, with their ids.
- **Find a user by email** (`find_user_by_email`): The user of a workspace with this email.
- **List channels** (`list_channels`): A workspace's channels (or its archived ones), with their ids.
- **Look up a channel** (`get_channel`): One channel, by id.
- **Add a channel** (`create_channel`): A new channel in a workspace, public if asked, with the users named.
- **List threads** (`list_threads`): A channel's threads, the last written in first (up to 500).
- **Look up a thread** (`get_thread`): One thread, by id.
- **Start a thread** (`create_thread`): A new thread in a channel, with a title and a first post; the people named - or everyone - are told.
- **Change a thread** (`update_thread`): Changes a thread's title or its first post.
- **List a thread's comments** (`list_comments`): A thread's comments, the newest first unless asked (up to 500).
- **Comment on a thread** (`add_comment`): A comment in a thread; it can close the thread or open it again as it is posted.
- **List conversations** (`list_conversations`): Your conversations (direct messages) in a workspace, up to 500.
- **Open a conversation** (`get_or_create_conversation`): The conversation (direct messages) with one user or several, made when there is none.
- **List a conversation's messages** (`list_messages`): A conversation's messages, the newest first unless asked (up to 500).
- **Send a direct message** (`send_message`): A message in a conversation (see Open a conversation for its id).
- **Search** (`search`): Threads and messages of a workspace that hold words, the last written in first.

## Triggers

- **A new thread** (`new_thread`): Each thread started in a channel, the channel's threads asked for every couple of minutes.
- **A new comment** (`new_comment`): Each comment in a thread, its comments asked for every couple of minutes.
- **A new direct message** (`new_message`): Each message in a conversation, its messages asked for every couple of minutes.

Each asks Twist every 2 minutes for the newest 100 and runs what was not seen before; the first poll runs nothing. **A new thread** lists the threads last written in first, so a burst of more than 100 threads between two polls could pass some by.

## Not done

- Twist's own webhooks (it can call an address for each new thread, comment or message): Twist puts no signature on what it sends - only the address is secret - so a trigger here cannot check a delivery; the triggers ask Twist's lists instead.
- Attachments, reactions, groups, the inbox, action buttons, moving and removing threads, changing and removing comments and messages.
- More than 500 of a list (Twist gives up to 500 at once).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Twist documents it.

```sh
openduct app check apps/twist --bar 80
openduct app test apps/twist
```
