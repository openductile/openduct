# Shippo

Shipping labels with [Shippo](https://goshippo.com): rates from every carrier on the account for a parcel, the label
bought for the rate chosen (or for a service known in advance), the label read again, and where a parcel is.

## Source

Written by hand from Shippo's API reference and its OpenAPI description,
<https://docs.goshippo.com/spec/shippoapi/public-api.yaml>, with its guides on authentication, labels (rate then buy,
and Instalabel), tracking, webhooks and webhook security (<https://docs.goshippo.com>), read on 2026-12-04:
`Authorization: ShippoToken <key>`, `POST /shipments`, `POST /transactions`, `GET /transactions` and
`/transactions/{id}`, `POST /tracks`, `GET /tracks/{carrier}/{number}`, and the `{detail}` refusal. Labels and
descriptions are our own words.

## Signing in

**An API key**: in Shippo, **Settings** → **API**, generate a token. `shippo_test_...` keys buy test labels that cost
nothing; `shippo_live_...` keys buy real ones, charged to the account.

## Actions

- **Get rates for a parcel** (`get_rates`): the addresses (`name`, `street1`, `city`, `state`, `zip`, `country`, and
  `phone` and `email` where a carrier wants them) and the parcels (`length`, `width`, `height`, `distance_unit`,
  `weight`, `mass_unit`); every rate comes back at once, with its `amount` (text, such as `"9.40"`), `currency`,
  `provider`, `servicelevel`, `estimated_days` and `attributes` (`CHEAPEST`, `FASTEST`, `BESTVALUE`). A carrier that
  gives no rate says why in `messages`.
- **Buy a label** (`buy_label`): for a rate's id, in the format given (the account's own when empty). Its `status` is
  `SUCCESS`, with `tracking_number`, `label_url` and `tracking_url_provider`; a label the carrier would not make
  (status `ERROR`) fails the step with the carrier's messages.
- **Buy a label for a chosen service** (`buy_label_for_service`): the same in one call, when the carrier account and
  service (`usps_priority`, `ups_ground`, ...) are known.
- **Get a label** (`get_label`): a label bought before, with a fresh `label_url` (each one runs out after a while).
- **List labels** (`list_labels`): newest first, by status, by where the parcel is and since a time; every page, up to
  1,000.
- **Track a parcel** (`get_tracking`): its `tracking_status` (`PRE_TRANSIT`, `TRANSIT`, `DELIVERED`, `RETURNED`,
  `FAILURE`, with the latest scan's details and place), `eta` and history.
- **Follow a parcel's tracking** (`follow_parcel`): asks Shippo to send `track_updated` for it to the account's
  webhooks, for a parcel whose label was bought elsewhere (labels bought through Shippo are followed already).

## Triggers

None of its own. Shippo's webhooks (`track_updated`, `transaction_created`, `transaction_updated`, ...) are set up in
Shippo (**Settings** → **API** → **Webhooks**), and Shippo's own way to check them is a token added to the address
(`?token=...`), which Shippo sends back with each one: point a webhook at a workflow whose trigger is a webhook with a
token, and add that token to the address in Shippo. The delivery's `data` is the label or the tracking. Shippo can
also sign deliveries (HMAC), but only once its team has set it up for the account, so this app does not ask for it.

## Not done

- Customs declarations, returns, batches, manifests, pickups, the address book, carrier accounts and orders.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - rates from two carriers, the
cheapest one's label bought, a label the carrier would not make, a label for a chosen service, a label read again,
labels on their way over two pages, a parcel tracked and one followed, and a key refused in Shippo's words.

```sh
openduct app check apps/shippo --bar 80
openduct app test apps/shippo
```
