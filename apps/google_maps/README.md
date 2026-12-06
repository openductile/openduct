# Google Maps

Addresses found on the map, routes with travel times (in traffic, too) and the best order for several stops, and
travel times between many places at once, from [Google Maps Platform](https://developers.google.com/maps).

## Source

Written by hand from Google's pages, read on 2026-12-04:

- Routes API: <https://developers.google.com/maps/documentation/routes/compute_route_directions> and the
  `computeRoutes` reference - `POST https://routes.googleapis.com/directions/v2:computeRoutes` with the
  `X-Goog-Api-Key` and `X-Goog-FieldMask` headers, waypoints by address, `travelMode`, `routingPreference`,
  `departureTime` and `optimizeWaypointOrder`.
- Route matrix: <https://developers.google.com/maps/documentation/routes/compute_route_matrix> -
  `POST https://routes.googleapis.com/distanceMatrix/v2:computeRouteMatrix`, answered with one element per pair.
- Geocoding API: <https://developers.google.com/maps/documentation/geocoding/requests-geocoding> -
  `GET https://maps.googleapis.com/maps/api/geocode/json`, whose refusals come with an answer of 200 and a `status`
  other than `OK` or `ZERO_RESULTS`.

Labels and descriptions are our own words.

## Signing in

**An API key**: in the Google Cloud console, pick or make a project, turn on the **Routes API** and the **Geocoding
API** (Google Maps Platform → APIs & Services), then **Keys & Credentials** → **Create credentials** → **API key**.
Google asks for a billing account on the project. Restrict the key to those two APIs.

## Actions

- **Find an address on the map** (`geocode`): the address written out in full, latitude and longitude, place id,
  postcode, country and every part of the address. Narrow it with `components` (`country:US`) or `region`.
- **Get a route** (`route`): from one place to another through stops in between; its length in metres and
  kilometres, minutes (in traffic with `TRAFFIC_AWARE`), minutes without traffic, each part's length and minutes, the
  encoded line of the route (for finding places along it), and with `best_order` the best order of the stops
  (`stop_order`, counted from 0).
- **Travel times between many places** (`drive_times`): every from-to pair in one request, each with the place of its
  from and to in the lists (counted from 0), whether a route was found, metres and minutes. Google allows up to 625
  pairs (50 when the places are addresses, 100 with `TRAFFIC_AWARE_OPTIMAL`).

A time to leave (`departure_time`) is never in the past: Google refuses it. Traffic (`traffic`) is for driving only.

## Triggers

None: Google Maps does not send events.

## Not done

- Places search, place details, distances by latitude and longitude only, toll prices, and the older Directions and
  Distance Matrix APIs.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up addresses - an address found, a refusal
with an answer of 200, a day's stops put in order, two technicians' drive times to a job, and a refusal in Google's
words.

```sh
openduct app check apps/google_maps --bar 80
openduct app test apps/google_maps
```
