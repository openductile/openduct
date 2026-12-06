# Facebook Messenger

Messenger conversations with a [Facebook Page](https://www.facebook.com/business/tools/messenger): each message people
send the Page as a trigger, and replies sent back as the Page.

## Source

Written by hand from Meta's Messenger Platform pages, Graph API **v27.0** (the version Meta's Send Messages page uses),
read on 2026-12-04: [Send Messages](https://developers.facebook.com/docs/messenger-platform/send-messages) and
[Webhooks](https://developers.facebook.com/docs/messenger-platform/webhooks), with the
[permissions](https://developers.facebook.com/docs/permissions/) and
[access levels](https://developers.facebook.com/docs/graph-api/overview/access-levels/) pages. Labels and descriptions
are our own words.

## Signing in

**A Page access token, and the Meta app's secret for its messages** (`facebook_messenger`):

1. Make a Meta app (developers.facebook.com, a Business app) and add the **Messenger** product.
2. Give the app the Page and generate a **Page access token** from a person who can moderate the Page, with
   `pages_messaging` (and `pages_manage_metadata`, to subscribe the app to the Page's messages).
3. Give the token, the Page's id, the app's secret (**App settings → Basic**) and a verify token of your choice.

**Meta's review.** With Standard Access - what a new app has - Meta sends the app only messages from people with a role
on the app (its admins, developers and testers), and the app may answer only them. To answer the Page's customers, the
app needs **Advanced Access** to `pages_messaging` and `pages_manage_metadata`, which takes Meta's **App Review** (a
recording of the app sending a Messenger message) and **Business Verification**.

## Actions

- **Send a message as the Page** (`send`, the default): text to a person by their id for this Page (the trigger's
  `sender_id`), as a reply (`RESPONSE`) or an update not in reply to a message (`UPDATE`). Both are allowed only within the standard
  messaging window - 24 hours from the person's last message (up to 7 days after one of Meta's click-to-Messenger
  ads); Meta refuses later messages.
- **Have the Page send its messages** (`subscribe_page`): subscribes the app to the Page's `messages`, once.

## Triggers

- **A new message to the Page** (`new_message`): Meta's webhook. Meta checks the address with the verify token, and
  signs each delivery with the app's secret (`X-Hub-Signature-256`); a delivery not so signed is refused. Each message
  runs by itself, with `sender_id` (to answer with), `page_id`, `mid`, `text`, `attachments` and `timestamp`. The
  Page's own replies and other events (reads, deliveries) start no run. A delivery is read up to 10 entries of 10
  events each.

  Setting it up: in the Meta app's **Messenger → Webhooks**, give the workflow's address as the callback URL and the
  credential's verify token, choose the `messages` field, then run **Have the Page send its messages** once.

## Not done

- Pictures and buttons sent, message tags (messages after the 24-hour window), typing indicators, postbacks, and
  Instagram messaging.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a reply, the Page subscribed, a
message after the window refused, Meta's address check, a batched delivery with an echo, and a forged delivery.

```sh
openduct app check apps/facebook_messenger --bar 80
openduct app test apps/facebook_messenger
```
