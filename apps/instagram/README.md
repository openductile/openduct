# Instagram

An Instagram professional account's comments and direct messages: each new comment and message as Meta sends it
(checked against your app's secret), answers in public under a comment or in private to its writer, direct
messages back, and comments hidden or removed. Graph API v27.0, the Instagram API with Unified Login.

Posting to Instagram stays in the **Facebook and Instagram** app (`facebook`); this one is for conversations.

## Source

Written by hand from Meta's Instagram Platform documentation (read 2026-12-04, Graph API v27.0): the Instagram API
with Unified Login (Get started, Authentication and access tokens, Permissions), Comment Moderation, the IG Comment
reference, Private Replies, the Messaging API (the messaging window, text of 1000 bytes at most), and Webhooks (Set
up, Fields, Examples). Labels are our own words.

## Signing in

The way a business signs in for its own account: the Instagram API with **Unified Login**, whose token belongs to a
system user of your business portfolio (it keeps working when a person leaves).

1. In Meta for Developers, an app owned by your business portfolio with the use case **Manage messaging & content on
   Instagram**; open **Customize > API setup with Unified login** and create a configuration (it asks for
   `instagram_basic`, `instagram_manage_messages` and `instagram_manage_comments`, among others).
2. **Generate access tokens**: add your Instagram professional account (accept the tester invitation in Instagram on
   the web), then **Generate token** - the credential's **access token**. How long it lasts is the configuration's
   choice, shown in its preview.
3. **Instagram account id**: `GET /me/assigned_instagram_accounts` with that token (Graph API Explorer).
4. **App secret** (App settings > Basic) and a **verify token** of your own: for the triggers.

### Meta's App Review

- Saving the configuration gives **Standard Access**: enough to work with accounts of people who have a role on
  the app - your own account, added as above.
- **Advanced Access** (App Review, with Business Verification, and the app Live) is needed for anyone else's
  account, and Meta's webhook setup asks for it for **comments** notifications (`comments`, `live_comments`), and
  for an app to receive notifications at all it must be Live.
- The permissions: `instagram_basic`, `instagram_manage_comments` (comments, replies, hiding, the comments webhook)
  and `instagram_manage_messages` (direct messages, private replies, the messages webhook). Meta's Instagram
  Messaging guide has an App Review page for apps that only answer the business's own account.

## Actions

- **Send a direct message** (`send_message`, the default): text to someone who wrote to the account
  (`recipient_id` = a new message's `sender_id`), within the messaging window their last message opened (24 hours
  for most; up to 7 days after a click-to-message ad). 1000 bytes at most.
- **Answer a comment in private** (`send_private_reply`): one message to the writer of a comment, within 7 days.
- **Answer a comment in public** (`reply_to_comment`), **Hide or show a comment** (`hide_comment`), **Remove a
  comment** (`delete_comment`), **List a post's comments** (`list_comments`, every page).
- **Send the account's comments and messages to the app** (`subscribe_account`): once, after the webhook settings.

## Triggers

- **A new comment** (`new_comment`): its `comment_id`, `text`, `from_id`, `username`, `media_id`, `parent_id` (for a
  reply to a comment) and `account_id`.
- **A new direct message** (`new_message`): its `message_id`, `text`, `sender_id`, `attachments`, `reply_to` and
  `account_id`. The account's own messages (echoes), messages unsent, and news such as a message read start no run.

For both: in the configuration's **Configure webhooks**, give the workflow's address as the callback URL and the
credential's verify token, subscribe to `comments` and `messages`, then run **Send the account's comments and
messages to the app** once. A Meta app has one callback address for Instagram: one workflow can take both fields,
or a workflow passes them on. Deliveries not signed with the app's secret are refused. A delivery's first ten
accounts are read (each account comes in an entry of its own).

## Not done

- Publishing, insights, mentions, hashtags, quick replies and templates, ice breakers, and the conversations list.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a direct message sent, a private
and a public answer to a comment, a comment hidden and removed, comments listed, the account subscribed, a message
outside the window refused, and the webhooks: Meta's check, a wrong verify token, a comment, a forged delivery, a
message beside its echo, and a message read passed.

```sh
openduct app check apps/instagram --bar 80
openduct app test apps/instagram
```
