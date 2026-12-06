# Pushcut

Notifications on a person's iPhone or iPad through [Pushcut](https://www.pushcut.io) that can run a shortcut or
open a link when tapped - "Order 1042 is paid: open it" - and shortcuts or HomeKit scenes run on a Pushcut
Automation Server, and widgets updated.

Written by hand from Pushcut's own API description: <https://api.pushcut.io/openapi.yaml> (OpenAPI 3.0, version
v1, with the files it refers to; fetched 2026-11-28; it names no licence, so labels and descriptions are our own
words). Reference: <https://www.pushcut.io/webapi.html>.

## Signing in

- **An API key** (`pushcut`): in the Pushcut app, **Account → API keys**. It goes in the `API-Key` header.

## Actions

- **Send a notification** (`send_notification`, the default): a notification defined in the Pushcut app, by name,
  with its own title, text, picture, sound, buttons and tap action when given; to all devices or some; now, after
  a delay, or at a set time.
- **Take back a notification** (`cancel_notification`).
- **List notifications** (`list_notifications`), **List devices** (`list_devices`).
- **Run a shortcut or a HomeKit scene** (`run_action`) on an Automation Server, **Cancel a delayed run**
  (`cancel_run`).
- **List online actions** (`list_subscriptions`), **Register an online action** (`create_subscription`), **Remove
  an online action** (`delete_subscription`).
- **List widgets** (`list_widgets`), **Update a widget** (`update_widget`).

A notification must first be defined in the Pushcut app; the API sends it by its name.

## Not done

- A trigger for online actions: Pushcut posts to a registered address when an action is run, but its description
  names no signature on that request, so it cannot start a workflow here as an app's own trigger. Register the
  address of a workflow's own webhook with Register an online action instead.
- Pictures sent as data or uploaded (`imageData`, `/images`), widget designs, and the v2 lists marked Beta
  (servers, logged notifications).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the description's schemas (`tests/`), with a made-up key. The description gives a
refusal's shape (`error`, `detailCode`) and one example of its words ("Something went wrong."), which the recorded
refusal uses; it lists no other messages.

```sh
openduct app check apps/pushcut
openduct app test apps/pushcut
```
