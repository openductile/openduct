# UPS

Shipping with [UPS](https://www.ups.com) on your own UPS account: what a parcel costs with each service and how many
days it takes, a label bought, a label voided, a parcel tracked, and an address checked before it goes on a label.

## Source

Written by hand from UPS's own OpenAPI descriptions, which its API reference (<https://developer.ups.com/api/reference>)
publishes in <https://github.com/UPS-API/api-documentation> (last changed 2026-11-30, read 2026-12-04):
`OAuthClientCredentials.yaml`, `Rating.yaml`, `Shipping.yaml`, `Tracking.yaml` and `AddressValidation.yaml`. Labels
and descriptions are our own words.

## Signing in

1. At <https://developer.ups.com>, sign in with your ups.com user and add an app linked to your UPS account, with
   the APIs this app uses: Rating, Shipping, Tracking and Address Validation.
2. The app's page shows its **Client ID** and **Client Secret**. Enter them with your **UPS account number** (the
   6-character shipper number - needed to buy labels and to see your own negotiated rates).

OpenDuct trades them for a token (OAuth client credentials, the ID and secret sent as HTTP basic) and renews it as it
runs out. Choose **in UPS's test environment** to try labels on `wwwcie.ups.com` without paying for them.

## Actions

- **Get rates for a parcel** (`get_rates`): one parcel from `ship_from` to `ship_to` (each a record: `name`, `phone`,
  `address1`, `address2`, `city`, `state`, `postal_code`, `country` as two letters, and `residential` for the
  receiver), its `weight` (LBS or KGS) and `dimensions`. Gives one rate for each service - or the one `service` named -
  with `carrier`, `service` (its code), `service_name`, `amount` (the account's own price when UPS gives one),
  `list_amount`, `currency`, `days` (business days in transit), `delivery_date` (YYYY-MM-DD) and `guaranteed`.
- **Buy a label** (`create_shipment`): the same addresses and parcel, the `service` (03 Ground when empty), a
  `description` and a `reference` printed on the label; charged to the account. Gives `shipment_id`,
  `tracking_number`, the label as Base64 (`label_base64`, in `label_format`: GIF, or ZPL, EPL or SPL for a label
  printer), `amount` and `currency`. A convert step turns the Base64 into a file to print or attach.
- **Void a label** (`void_shipment`): a label not used, by its shipment id, so it is not charged.
- **Track a parcel** (`track_parcel`): `status` (UPS's words), `status_type`, `delivered` (UPS gave a delivered date),
  `delivery_date` (the scheduled date, or the day it was delivered), `last_scan_at` (the place's local time, as
  `YYYY-MM-DDTHH:MM:SS`), `last_scan_location`, and every scan in `activity`, newest first. A number UPS does not know
  is refused in its words.
- **Check an address** (`validate_address`): `valid`, `ambiguous` (with `candidates`, the addresses it could be, as
  UPS writes them, with ZIP+4), `not_found`, and whether it is `Residential` or `Commercial`. UPS checks street
  addresses in the US and Puerto Rico.

## Triggers

None. UPS sends tracking updates only to a subscription made for each tracking number (Track Alert); track parcels
on a schedule with **Track a parcel** instead.

## Not done

- Pickups, returns, customs papers, freight, paperless invoices, Track Alert subscriptions, and several parcels in one
  shipment.
- Signing in for another UPS customer (UPS's authorization-code sign-in): this app ships on the account's own UPS
  account.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - rates for every service with
transit days and negotiated prices, a Ground label bought in the test environment, a label voided, a parcel in transit
and one delivered, a tracking number UPS does not know, and an address with a better match.

```sh
openduct app check apps/ups --bar 80
openduct app test apps/ups
```
