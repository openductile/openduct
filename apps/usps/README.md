# USPS

The [United States Postal Service](https://www.usps.com)'s own APIs: an address checked and corrected to the USPS
standard (with whether USPS can deliver to it), the city and state of a ZIP code, what a parcel costs by mail class
with the delivery days USPS commits to, and a parcel tracked.

## Source

Written by hand from the OpenAPI descriptions published with each API's documentation at
<https://developers.usps.com/apis> (read 2026-12-04): OAuth 2.0 v3, Addresses v3, Shipping Options v3 and Tracking
v3r2. Tracking v3r2 is the one USPS asks for: the older Tracking 3.0 is retired on 2027-07-31. Labels and
descriptions are our own words.

## Signing in

1. Sign in at <https://developers.usps.com> with a USPS business account and add an app.
2. The app's page shows its **Consumer Key** and **Consumer Secret**: enter them.

OpenDuct trades them for a token (OAuth client credentials) and renews it as it runs out.
Choose **in USPS's testing environment** to use `apis-tem.usps.com`. The APIs this app uses - Addresses, Shipping
Options and Tracking - must be available to the app in the USPS developer portal.

## Actions

- **Check an address** (`validate_address`): `address1`, `address2`, `city`, `state`, `postal_code` (with ZIP+4) as
  USPS standardizes them, and `dpv_confirmation` - `Y` the delivery point is confirmed, `D` or `S` the apartment or
  suite is missing or not recognized, `N` not confirmed - with `business`, `vacant`, `return_code` (31 an exact
  match, 32 more is needed, 22 several matches, 21 not found) and `return_text`. An address USPS cannot find is
  refused in its words.
- **City and state of a ZIP code** (`city_state`).
- **Get prices for a parcel** (`get_rates`): between two ZIP codes, its `weight` in pounds and `dimensions` in
  inches, for every mail class (or `mail_class`), at COMMERCIAL prices (online labels) or RETAIL. Gives, for each
  mail class, its cheapest option: `carrier`, `service`, `service_name`, `amount`, `currency`, `commitment` (USPS's
  words, such as "2 Days"), `days`, `delivery_date` and `guaranteed`.
- **Track a parcel** (`track_parcel`): `status`, `status_category`, `status_summary`, `mail_class`,
  `expected_delivery_date` (or the predicted one), the `last_event` with its time and place, and every event,
  newest first. A number USPS does not know gives `found: false`.

## Triggers

None: USPS's tracking subscriptions are a separate API that needs its own approval. Track parcels on a schedule with
**Track a parcel** instead.

## Not done

- Labels: USPS's Domestic Labels API needs a USPS payment account linked to the app and a payment authorization
  token made for each label (Payments API), which this app does not make.
- International prices, pickups, post office locations, and tracking subscriptions.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - an address standardized and
confirmed, one missing its apartment, the city of a ZIP code, prices for two mail classes, an item out for delivery, and
an address without a street refused.

```sh
openduct app check apps/usps --bar 80
openduct app test apps/usps
```
