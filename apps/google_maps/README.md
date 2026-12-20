# Google Maps

Addresses found on the map, places by trade and area with their ratings and contact details, routes with travel
times (in traffic, too) and the best order for several stops, and travel times between many places at once, from
[Google Maps Platform](https://developers.google.com/maps).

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

And, read on 2026-12-19, for places:

- Places API (New), Text Search: <https://developers.google.com/maps/documentation/places/web-service/text-search> -
  `POST https://places.googleapis.com/v1/places:searchText`, 20 places a page and 60 in all, the required
  `X-Goog-FieldMask` whose fields set the price.
- Nearby Search: <https://developers.google.com/maps/documentation/places/web-service/nearby-search> -
  `POST .../v1/places:searchNearby`, a circle of up to 50,000 m, up to 20 places, no pages.
- Place Details: <https://developers.google.com/maps/documentation/places/web-service/place-details> -
  `GET .../v1/places/{id}`.
- Its policies, <https://developers.google.com/maps/documentation/places/web-service/policies>, and section 15 of the
  Service Specific Terms, <https://cloud.google.com/maps-platform/terms/maps-service-terms>.

Labels and descriptions are our own words.

## Signing in

**An API key**: in the Google Cloud console, pick or make a project, turn on the **Routes API** and the **Geocoding
API** - and, for the places actions, the **Places API (New)** - (Google Maps Platform → APIs & Services), then **Keys
& Credentials** → **Create credentials** → **API key**. Google asks for a billing account on the project. Restrict
the key to the APIs you turned on. The key is your own: Google bills your project for what the steps ask.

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
- **Search places** (`search_places`): what Google Maps finds for words such as `plumbers in Leeds`, of a `type` if
  given, preferring places around a point (`near`, as `latitude,longitude`, and `radius`); 20 unless `max` says, up
  to 60, which is the most Google gives.
- **Find places near a point** (`nearby_places`): the places within `radius` metres of `near`, of the `types` given,
  the best known first or the nearest; up to 20.
- **Get a place** (`place`): one place by its id, as it is now.

Each place comes as `id`, `name`, `address`, `lat`, `lng`, `types`, `status`, `maps_url`, `website`, `phone`,
`phone_international`, `rating`, `ratings` (how many) and `hours`; what was not asked for is empty.

**What you ask for sets the price.** `fields` lists what to ask for about each place. When empty: `name`, `address`,
`location`, `types`, `status` and `maps_url`, which Google bills at its Pro price. Adding `website`, `phone`,
`rating`, `ratings` or `hours` makes the request its Enterprise price. The `id` always comes. A word `fields` does
not take is refused before anything is sent.

**What Google's terms let you keep.** A place's id may be kept for good, and its latitude and longitude for 30 days.
The rest - names, addresses, ratings, phone numbers - is to be read again when it is needed (**Get a place** by the
id you kept), not copied into a store of your own. Where you show it, name Google Maps as the source, and do not
show it on a map that is not Google's. Read the terms linked above before building on this: they are Google's, and
they change.

A time to leave (`departure_time`) is never in the past: Google refuses it. Traffic (`traffic`) is for driving only.

## Triggers

None: Google Maps does not send events.

## Not done

- A search limited to a rectangle, a point given as an address (find it first with **Find an address on the map**),
  filters by rating, price or open now, a place's reviews and photos, and autocomplete.
- Distances by latitude and longitude only, toll prices, and the older Directions, Distance Matrix and Places APIs.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up addresses - an address found, a refusal
with an answer of 200, a day's stops put in order, two technicians' drive times to a job, and a refusal in Google's
words.

The places actions (added 2026-12-19), with made-up places: a search over two pages that stops at the number asked
for, a search whose `fields` make the field mask and that reads one page, a search that finds nothing, a word
`fields` does not take refused unsent, a key whose project has not turned the Places API on (403), a nearby search,
and one place with its opening hours.

```sh
openduct app check apps/google_maps --bar 80
openduct app test apps/google_maps
```
