# Zulip

Messages, channels and people in a [Zulip](https://zulip.com) organization: messages sent to channels and people, read, edited and reacted to; channels made and found; users found.

Made by `openduct app from-openapi` from Zulip's API description, <https://github.com/zulip/zulip/blob/2d436719f565bd026b3e5364db2846ef8d471904/zerver/openapi/zulip.yaml> (OpenAPI 3, Apache-2.0), fetched on 2026-11-28, then finished by hand. The vendor's API reference: <https://zulip.com/api/rest>.

## Signing in

- **A bot's (or your) email and API key** (`zulip`): in Zulip, **Personal settings → Bots → Add a new bot** (a generic bot) gives a bot's email and API key; your own key is under **Personal settings → Account & privacy**. Give your Zulip's address too (`https://example.zulipchat.com`, or your own server's). The email and key are sent as HTTP basic.

## Good to know

- Zulip takes its inputs as a form, and lists inside it as JSON: the app writes them so.
- A message goes to a *topic* of a *channel* (Zulip called channels streams: ids are still `stream_id`).
- **List messages** reads the newest messages (up to 100, or as many as asked); a channel's, a topic's or a search's when named. A name with a double quote in it cannot be asked for.
- What a bot may read and do is what its user may: subscribe the bot to the channels it should read.

## Actions

- **Send a message to a channel** (`send_message`): A message in a topic of a channel; its text may be Markdown.
- **Send a direct message** (`send_direct_message`): A direct message to one person or several, by their ids or emails; its text may be Markdown.
- **List messages** (`list_messages`): The newest messages of a channel, a topic, a sender or a search - or of everything you may read: up to 100, the oldest of them first. From the oldest instead: `anchor: oldest`, `num_before: 0` and `num_after` how many (the sender and `num_after` added 2026-12-04, tested with a recorded exchange only).
- **Look up a message** (`get_message`): One message, by id.
- **Edit a message** (`update_message`): Changes a message's text or topic, or moves it to another channel.
- **Delete a message** (`delete_message`): Removes a message for good (it needs the right to).
- **Add an emoji reaction** (`add_reaction`): Puts an emoji on a message.
- **Remove an emoji reaction** (`remove_reaction`): Takes your emoji off a message.
- **Schedule a message** (`schedule_message`): A message to a channel (by id) or to users, sent at a time to come.
- **List channels** (`list_channels`): The channels you may see, with their ids.
- **Look up a channel** (`get_channel`): One channel, by id.
- **Subscribe to a channel (or make one)** (`subscribe`): Subscribes you - or the users named - to a channel, making the channel when there is none of that name.
- **Change a channel** (`update_channel`): Changes a channel's name or description, makes it private or public, or archives it.
- **List your channels** (`list_subscriptions`): The channels you are subscribed to.
- **List a channel's subscribers** (`list_channel_members`): The ids of the users subscribed to a channel.
- **List users** (`list_users`): The organization's users, with their ids and emails.
- **Look up a user by email** (`get_user_by_email`): One user, by email.
- **Look up a user** (`get_user`): One user, by id.
- **Look up yourself** (`get_own_user`): The user (or bot) the credential is of: its id, name, email and role.
- **Add a user** (`create_user`): A new user account (it needs the right to make users).
- **List user groups** (`list_user_groups`): The organization's user groups, with their members' ids.

## Triggers

- **A new message** (`new_message`): Each new message of a channel or a topic - or of everything the bot may read - asked for every minute or so.

The trigger reads the newest 100 messages each minute and runs those not seen before; the first poll runs nothing. More than 100 new messages in a minute would be passed by.

## Not done

- File uploads (multipart), and the event queue Zulip offers for messages as they come: the trigger asks for the newest messages every minute instead.
- Outgoing webhooks: Zulip can call an address when a bot is mentioned, with a token in the body; not built here.
- Drafts, saved snippets, invitations, linkifiers, custom emoji, profile fields, presence and status, settings.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference. Most answers are made from the API description's schemas.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Zulip documents it.

```sh
openduct app check apps/zulip --bar 80
openduct app test apps/zulip
```
