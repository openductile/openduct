# EasyPost

Shipping with [EasyPost](https://www.easypost.com): rates for a parcel, a label bought for a chosen service, a
shipment read back, parcels tracked, and EasyPost's events (a parcel's tracking updated) as they happen.

## Source

Written by hand from EasyPost's API reference, <https://docs.easypost.com>, read as markdown on 2026-12-04: the pages
for authentication, shipments (create with rates, one-call buy, retrieve), trackers (create, retrieve, list),
pagination, errors, events and webhooks (with custom headers). EasyPost publishes no machine-readable description:
labels and descriptions here are our own words.

## Signing in

**An API key**: in EasyPost, **Account settings** → **API Keys** (an EasyPost wallet and a ship-from address come
first). A test key makes test labels and test events at no cost; a production key buys real labels. EasyPost takes the
key as the user name of HTTP basic sign-in, with no password.

## Actions

- **Get rates for a parcel** (`get_rates`): the addresses and the parcel (inches and ounces); every rate the account's
  carriers give (`carrier`, `service`, `rate` as text, `est_delivery_days`). Nothing is bought.
- **Buy a label for a chosen service** (`buy_label_for_service`): EasyPost's one-call buy, for a carrier account and
  service known in advance (`Priority`, `GroundAdvantage`, `NextDayAir`, ...); the shipment comes back with its
  `tracking_code`, `postage_label.label_url` and `tracker`.
- **Get a shipment** (`get_shipment`): its addresses (the customer's name and email in `to_address`), parcel, label,
  tracking code and status.
- **Track a parcel** (`track_parcel`): a tracker for a parcel shipped elsewhere; the same code and carrier within three
  months gives the same tracker back.
- **Get a tracker** (`get_tracker`): `status` (`pre_transit`, `in_transit`, `out_for_delivery`, `delivered`,
  `available_for_pickup`, `return_to_sender`, `failure`, ...), `est_delivery_date`, each scan and the `public_url`.
- **List trackers** (`list_trackers`): newest first, by tracking code and carrier, or since a time; every page, up to
  1,000.

## Triggers

- **An event** (`event`): each event EasyPost sends, `tracker.updated` unless the workflow lists others
  (`tracker.created`, `refund.successful`, `batch.updated`, ...). The run's value is EasyPost's event: `description`
  (its name), `result` (the tracker, with `status`, `tracking_code`, `shipment_id` and `public_url`) and
  `previous_attributes`. Turning the workflow on adds a webhook for its address (`POST /v2/webhooks`), with a random
  token in a header of its own (`X-Webhook-Token`, one of EasyPost's custom headers); each delivery must carry it, and
  turning the workflow off deletes the webhook. A test key's webhook gets test events. EasyPost keeps custom header
  values as plain text on its side.

## Not done

- **EasyPost's own signature** (`X-Hmac-Signature`): how it is worked out is described only in its client libraries
  and a help-centre article, so this app checks its own token instead.
- Buying a rate chosen after rating (the two-step buy), insurance and refunds, customs, batches, pickups, addresses,
  carrier accounts and reports.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - rates for a parcel, a label in one
call, a shipment read back, a parcel tracked, read and listed over two pages, an address refused field by field, a key
refused, and the event trigger registered, taken away, run, passed over and refused.

```sh
openduct app check apps/easypost --bar 80
openduct app test apps/easypost
```
