# AfterShip

[AfterShip](https://www.aftership.com) tracks shipments across couriers: trackings added, looked up, changed,
re-tracked, marked done and deleted, and each status update (in transit, out for delivery, delivered, a failed
attempt, an exception) as a trigger.

## Source

Written by hand on 2026-12-04 for AfterShip's Tracking API, version 2026-07
(<https://www.aftership.com/docs/tracking/2026-07>). Those pages refuse scripted reading, so the requests follow
AfterShip's own Tracking SDK for the same version (<https://github.com/AfterShip/tracking-sdk-python>, branch
`2026-07`: `tracking/api/tracking.py`, its models, the `as-api-key` header and the `{meta, data}` answer), and the
webhook follows the Webhook Signature and Webhook Specifications pages as AfterShip's search results quote them.
Labels and descriptions are our own words.

## Signing in

**An API key** (`aftership`): AfterShip's *Settings → API keys*. For the trigger, the same credential's **webhook
secret** (*Settings → Notifications → Webhooks*).

## Actions

- **List trackings** (`list_trackings`): by status (`tag`), courier, tracking numbers, order or words, or changed
  or added since a time; up to 1,000.
- **Add a tracking** (`create_tracking`), with its order and the buyer (name, email, phone).
- **Get a tracking** (`get_tracking`) and **Change a tracking** (`update_tracking`).
- **Track again** (`retrack`), **Mark a tracking done** (`mark_completed`: DELIVERED, LOST or RETURNED_TO_SENDER)
  and **Delete a tracking** (`delete_tracking`).

## Triggers

- **A shipment's status changed** (`tracking_update`): each update AfterShip sends, its `aftership-hmac-sha256`
  signature checked with the webhook secret; only the statuses asked for, when given. A run gets `event`,
  `event_id`, `first_of_its_status`, `at` (a Unix time) and `tracking` (the tracking as AfterShip sends it).
  AfterShip's API has no way to add a webhook: the address is added under *Settings → Notifications → Webhooks*.
  AfterShip may send an update more than once: the run's id is its `event_id`, and a workflow that tells a customer
  keeps its own key of what it told them.

## Not done

Couriers (listing and detecting), courier connections, estimated delivery dates, and the older `am-webhook-signature`
header some old accounts still send.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, a refusal, and the
trigger signed, forged and not asked for.

```sh
openduct app check apps/aftership --bar 80
openduct app test apps/aftership
```
