# FedEx

Shipping with [FedEx](https://www.fedex.com) on your own FedEx account: what a parcel costs with each service and how
many days it takes, a label bought, a label cancelled, a parcel tracked, and an address checked before it goes on a
label.

## Source

Written by hand from FedEx's API documentation (<https://developer.fedex.com/api/en-us/catalog.html>, read
2026-12-04) and the OpenAPI descriptions its pages are made from: API Authorization, Rates and Transit Times, Ship,
Track and Address Validation. Labels and descriptions are our own words.

## Signing in

1. At <https://developer.fedex.com>, sign in with your fedex.com user and create a project with the APIs this app
   uses (Rates and Transit Times, Ship, Track, Address Validation), linked to your FedEx account.
2. The project's page shows an **API key** and a **Secret key** - test keys for the sandbox, production keys once the
   project is moved to production. Enter them with your 9-digit **FedEx account number**.

OpenDuct trades them for a token (OAuth client credentials) and renews it as it runs out, an hour at a time. Choose
**FedEx's sandbox** to try it with the test keys on `apis-sandbox.fedex.com`.

## Actions

- **Get rates for a parcel** (`get_rates`): one parcel from `ship_from` to `ship_to` (records with `city`, `state`,
  `postal_code`, `country` as two letters, and `residential` for the receiver), its `weight` (LB or KG) and
  `dimensions`. Gives one rate for each service - or the one `service` named - with `carrier`, `service`,
  `service_name`, `amount` (the account's price), `list_amount`, `currency`, `transit` (FedEx's words, such as
  `THREE_DAYS`), `days` (as a number, up to seven) and `delivery_date` (YYYY-MM-DD) when FedEx gives one.
- **Buy a label** (`create_shipment`): the addresses (with `name` or `company`, `phone`, `address1`, `address2`), the
  parcel, the `service` (FEDEX_GROUND when empty; GROUND_HOME_DELIVERY for a home in the US) and a `reference` printed
  on the label; charged to the account. Gives `tracking_number`, the label as Base64 (`label_base64`, PDF by default,
  or PNG, ZPLII, EPL2), `amount` and `currency`. A convert step turns the Base64 into a file to print or attach.
- **Cancel a label** (`cancel_shipment`): a label not used, by its tracking number.
- **Track a parcel** (`track_parcel`): `status` and `status_code`, `delivered` (FedEx gave a delivery time),
  `delivery_date` (the day delivered, or the estimated day), `last_scan_at` (with its time zone), `last_scan_location`,
  and every scan in `activity`, newest first. A number FedEx does not know gives `found: false` and FedEx's words in
  `status`.
- **Check an address** (`validate_address`): the address as FedEx resolves it (`address1`, `city`, `state`,
  `postal_code` with its ZIP+4), `classification` (BUSINESS, RESIDENTIAL, MIXED or UNKNOWN), `delivery_point`,
  `resolved`, and FedEx's `messages`.

## Triggers

None: FedEx's tracking notifications are set up per shipment or by a FedEx partner programme. Track parcels on a
schedule with **Track a parcel** instead.

## Not done

- Pickups, returns, customs papers, freight, several parcels in one shipment, and the parent-child sign-ins for
  integrators.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - rates for two services with
account and list prices, a Home Delivery label in the sandbox, a label cancelled, a parcel in transit, a tracking number
not found, an expired token refused, and an address resolved.

```sh
openduct app check apps/fedex --bar 80
openduct app test apps/fedex
```
