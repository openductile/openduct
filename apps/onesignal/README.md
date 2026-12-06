# OneSignal

Push notifications with [OneSignal](https://onesignal.com): sent to people by your own user ids or to segments, now
or later, read back with their delivery counts, cancelled, and people's tags set; and a run for each new message.

## Source

Written by hand from OneSignal's REST API reference and its OpenAPI description
(<https://documentation.onesignal.com/openapi.json>, version 11.6;
<https://documentation.onesignal.com/reference/push-notification>), read on 2026-12-04: the `Authorization: Key ...`
header, creating a push message, viewing and cancelling messages, viewing and updating a user by alias, and the
`{errors: [...]}` refusals. Labels and descriptions are our own words.

## Signing in

**An App API key**: in OneSignal, **Settings** → **Keys & IDs**: copy the **App ID**, and **Add Key** for an App API
key. A person is found by your own user id for them - the `external_id` your app sets with OneSignal's `login` when
they sign in - so a workflow can reach them by the id your shop or product knows them by.

## Actions

- **Send a push notification** (`send_push`): to people by their user ids (up to 20,000) or to segments; a title,
  the text, a link and data for your app; now or at a time; a `key` (a UUID) makes OneSignal send it once only, for
  30 days. A message OneSignal could not send (no one subscribed) fails the step with OneSignal's reason.
- **List messages** (`list_messages`): newest first, with how many were sent, failed and clicked; up to 500.
- **Get a message** (`get_message`) and **Cancel a message** (`cancel_message`): one scheduled or still going out.
- **Get a person** (`get_user`): their tags, language, country and subscriptions, by your user id.
- **Set a person's tags** (`set_tags`): an empty value takes a tag off.

## Triggers

- **A new message** (`new_message`), asked every 15 minutes: each new message of the app, from the dashboard, the API
  or an automation. OneSignal's own webhooks are for web push in the browser (displayed, clicked, dismissed), sent from
  the subscriber's browser, so they are not used. The first poll notes the messages there and runs nothing.

## Not done

- Email and SMS messages, templates, segments, Journeys, in-app messages, Live Activities, and creating users or
  subscriptions.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a push to one person with a link
and data, one to a segment later, messages listed, one read and one cancelled, a person read and tagged, a refusal in
OneSignal's words, a message not sent (no one subscribed), and the trigger's first poll and a new message after it.

```sh
openduct app check apps/onesignal --bar 80
openduct app test apps/onesignal
```
