# Zoom Team Chat

Messages in [Zoom Team Chat](https://www.zoom.com/en/products/team-chat/): posted to a channel or sent to a contact
as the person who signs in, replies in a thread, and the person's channels and messages read back - such as each big
new deal announced in the sales channel, or a morning digest of what a channel said.

## Source

Written by hand from Zoom's Chat API reference, <https://developers.zoom.us/docs/api/chat/> (its Markdown form,
<https://developers.zoom.us/docs/api/chat.md>, OpenAPI 3.1.1, API version 2), read on 2026-12-04: `POST
/chat/users/me/messages`, `GET /chat/users/me/channels`, `GET /chat/users/me/messages`, their granular scopes and the
`{code, message}` refusals. Labels and descriptions are our own words.

## Registering this installation with Zoom (once, by its admin)

1. In the [Zoom App Marketplace](https://marketplace.zoom.us), **Develop → Build App → General App**, managed by
   each user (user-managed).
2. In the app's OAuth settings, give the redirect URL shown in OpenDuct under **Settings → App sign-ins**
   (`https://<your studio>/oauth/callback`).
3. Under **Scopes**, add only: `team_chat:write:user_message` (post), `team_chat:read:list_user_channels` (list
   channels) and `team_chat:read:list_user_messages` (read messages). Zoom asks a person for the scopes the app has;
   the sign-in names none of its own.
4. Copy the **Client ID** and **Client secret** into **Settings → App sign-ins → Zoom Team Chat**.

This is a registration of its own, beside the Zoom (meetings) app's, so a workflow that only posts messages never
holds a token that can change meetings.

## Connecting an account

Under Credentials, add a Zoom Team Chat credential and **Connect**: messages are posted as the person who signs in,
to channels they are in and contacts they have. A team often signs in with a shared account made for the purpose.

## Actions

- **Post a message** (`send_message`, the default): to a channel by its id, or to a contact by email address; a
  reply in a thread when the message it answers is given. Gives the new message's id.
- **List my channels** (`list_channels`): each channel's id, name, type and link - where a channel's id comes from.
- **List messages** (`list_messages`): a channel's messages, or those with one contact, on a day or from a time on.

## Triggers

None. Zoom's chat events need the address checked by answering a challenge with an HMAC of Zoom's token, which an app
file cannot work out; a workflow that reacts to messages asks with **List messages** on a schedule.

## Not done

- Chatbot messages (`/im/chat/messages`, a Zoom chatbot app of its own), rich text, mentions, files and interactive
  cards, scheduled messages, editing and deleting messages, reactions, and managing channels and their members.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a message to a channel, a reply to
a contact, channels over two pages, a day's messages, and a refusal in Zoom's words.

```sh
openduct app check apps/zoom_team_chat --bar 80
openduct app test apps/zoom_team_chat
```
