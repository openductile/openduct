# Discord

Messages, threads, reactions and roles in a [Discord](https://discord.com) server through a bot; slash commands and
buttons as people use them; and a channel's webhook.

## Signing in

- **A bot** (a Discord bot credential): in the [Developer Portal](https://discord.com/developers/applications), your
  application's **Bot** page gives the bot's token. Invite the bot to the server with the permissions it needs (Send
  Messages, Add Reactions, Create Public Threads, Manage Roles for roles). For slash commands and buttons, copy the
  **Public Key** from **General Information** into the credential too.
- **A webhook** (a Discord webhook credential): in a channel's settings, **Integrations → Webhooks → New Webhook**; copy
  its address. It posts to its own channel, and does nothing else.

## Actions

- **Post a message** (`send`): with a webhook to its channel, under a name of your choice; with a bot to `channel_id`.
- **Send a message to a channel** (`send_message`): with embeds and buttons (Discord's components) when given.
- **Reply to a message** (`reply`), **Edit a message** (`edit_message`), **React to a message** (`react`: an emoji
  such as 👍, or a server's own as `name:id`).
- **Start a thread from a message** (`create_thread`) and **Start a thread** (`start_thread`, a public one).
- **List a server's channels** (`list_channels`; Discord leaves threads out).
- **List a server's members** (`list_members`, with a bot that has the Server Members intent): each with when they
  joined and the name shown; every page.
- **List a channel's messages** (`list_messages`, with a bot): the newest first, up to 1,000, or those before a given
  one; their text needs the Message Content intent. Both tested with recorded exchanges only (added 2026-12-04).
- **Give a member a role** (`add_role`) and **Take a role from a member** (`remove_role`).
- **Answer a slash command or a button** (`answer_interaction`): sets the reply the trigger began, within 15 minutes;
  **Send a follow-up** (`follow_up`), `private` for the person alone.

## Triggers

- **A slash command or a button used** (`interaction`): Discord sends each one to the workflow's address, signed
  with Ed25519 (the `X-Signature-Ed25519` and `X-Signature-Timestamp` headers, over the time and the body), checked
  with the credential's public key; an unsigned one, a forged one and one signed more than five minutes ago are
  refused with 401. Discord's check of the address (a PING) is answered with a PONG. Within its three seconds Discord
  is answered that the bot is thinking (for a button, that the message is being updated), and the workflow answers
  with **Answer a slash command or a button**. `command` keeps one slash command's runs; `private` makes the answer
  the person's alone. A run gets `kind` (command, button or form), `command`, `options` and `option` (the first
  option's value), `custom_id`, `user`, `guild_id`, `channel_id`, `token`, `application_id` and the whole
  `interaction`.

  Setting it up: turn the workflow on, then in the Developer Portal's **General Information** give its address as the
  **Interactions Endpoint URL** (Discord checks it then). Register the slash commands there or with Discord's API.
- **A member joined** (`member_joined`, with a bot): Discord sends no webhook when someone joins, but it posts a join
  message (type 7) in the server's system channel. The channel's newest 100 messages are read every 5 minutes and each
  join message starts a run - bots that join are passed over - with `user_id`, `username`, `name`, `joined_at`,
  `channel_id` and `message_id`. The server must have **Send a random welcome message when someone joins** on
  (Server Settings, Engagement), and the bot must view the channel and read its history. More than 100 joins between
  two polls: those past the newest 100 are missed. Tested with a recorded exchange only (added 2026-12-03).
- **A message posted in a channel** (`message_posted`, with a bot): for servers run by typed commands (`!img a red
  bicycle`), keywords or a support channel. The channel's newest messages are read every minute and each new one
  starts a run, once, oldest first: every message, or only those that start with `starts_with` (case and spaces
  around it aside), or only those that mention the bot (`mentions_bot`). A run gets `text`, `command` (what follows
  `starts_with`), `author_id`, `author`, `name`, `bot`, `message_id`, `channel_id`, `posted_at`, `attachments` (each
  `name`, `type`, `size`, `url`) and `reply_to`. One person's messages run one after another, and a workflow's
  `gather` can join their quick ones into one run.

  Setting it up, from Discord's own rules (its API reference, *Get Channel Messages* and *Message Content Intent*,
  read 2026-12-19):
  - Turn on the **Message Content intent** (Developer Portal, the application's **Bot** page). Without it Discord
    gives each message with its text and files empty - except messages that mention the bot, so `mentions_bot`
    works without the intent.
  - Invite the bot with **View Channel**, **Read Message History** and **Send Messages**.
  - In a private channel, add the bot (or its role) to the channel's members. Without Read Message History Discord
    gives no messages and no error: a trigger that never starts is first a channel the bot cannot read.
  - Bots' messages start nothing. `include_bots` takes other bots' too, and only with `bot_id` (the bot's own user
    id) given, so that the bot's own messages never start a run. With `bot_id`, a mention counts only when it is
    of this bot; without it, a mention of any bot counts.
  - An attached file's address is signed by Discord and stops working after a while: download it or pass it on in
    the run; never keep it.
  - More than 100 messages between two polls: the pages before are read too, as far back as an hour and 500
    messages. Older ones are missed.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) from Discord's documented requests and answers, and OpenDuct's own workflow and alert
tests. Interactions are tested with deliveries signed with a key made for the tests, as Discord documents the signature
(with Node's own Ed25519, not OpenDuct's).

The message trigger (added 2026-12-19), with made-up messages: only those starting with a word, with what follows
it; a picture attached and a reply; bots passed over, another bot taken when asked with the bot's own id, and not
without it; mentions with the other messages' text empty; a second poll that runs nothing twice; a first poll; an
empty channel; a full page from the last hour read on to the page before, and a full page of a quiet channel not.
