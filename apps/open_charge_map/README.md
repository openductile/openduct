# Open Charge Map

Electric vehicle charging sites from [Open Charge Map](https://openchargemap.org/), the open, non-profit registry:
near a place or along a route, with their connectors, power, cost and status.

## Source

Written by hand from Open Charge Map's API description, read on 2026-12-04: <https://github.com/openchargemap/ocm-docs>
(`Model/schema/ocm-openapi-spec.yaml`, server `https://api.openchargemap.io/v3`) - the `key` query parameter,
`GET /poi` with `latitude`, `longitude`, `distance`, `distanceunit`, `polyline`, `countrycode`, `levelid`,
`connectiontypeid`, `operatorid`, `maxresults`, `chargepointid` and `verbose=false`, and `GET /referencedata`.
Labels and descriptions are our own words.

## Signing in

**An API key**, free: sign in at <https://openchargemap.org/profile>, choose **My apps** from the **My profile** menu,
then **Register an application**.

Open Charge Map is a free service with a fair-use policy: no repeated identical requests, and a mirror of your own
for high volumes. Its data comes under mixed licences: name Open Charge Map and its data providers where you
show the sites.

## Actions

- **Find charging sites** (`find_chargers`): near a latitude and longitude, or along a route's encoded line (the
  `polyline` Google Maps' **Get a route** gives), within a distance (`km` or, when empty, miles). Each site has its
  id, name, address, distance, operator, cost, number of points, status, `max_power_kw` (its strongest connector),
  every connector (type, kW, how many, whether fast) and its page. Filter by level (`3` is DC fast charging),
  connector type, operator or country.
- **Get a charging site** (`get_charger`): one site by its id, in the same shape (a list of one).
- **Get the reference data** (`reference_data`): the ids and names of connector types, levels, usage types and
  statuses to filter by.

## Triggers

None: Open Charge Map does not send events.

## Not done

- Comments, photos and check-ins (they need a signed-in user), adding or editing sites, and the other output formats.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up sites - fast chargers along a route, one
site by id, the reference data, and a key refused.

```sh
openduct app check apps/open_charge_map --bar 80
openduct app test apps/open_charge_map
```
