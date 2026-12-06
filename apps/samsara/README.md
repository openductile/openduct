# Samsara

Fleet data in [Samsara](https://www.samsara.com): vehicles and their latest readings (odometers, engine hours, fuel,
location), routes with each stop's scheduled and estimated arrival, the addresses of stops and the contacts linked to
them, and Samsara's events (a stop's arrival time updated, a stop arrived at, a geofence entered) as they happen.

## Source

Written by hand from Samsara's API reference and its OpenAPI description,
<https://developers.samsara.com/openapi/samsara-api.json>, with its guides on authentication, regions, webhooks
(custom headers, Webhooks 2.0) and the route stop event schemas (<https://developers.samsara.com>), read on
2026-12-04. Labels and descriptions are our own words.

## Signing in

**An API token**: in the Samsara dashboard, **Settings** → **API Tokens** → **Add an API Token**, with read access to
vehicles, vehicle statistics, routes, addresses and contacts, and write access to webhooks for the trigger. Give the
region when the dashboard is `cloud.eu.samsara.com` (`eu`) or `cloud.ca.samsara.com` (`ca`); `us` otherwise.

## Actions

- **List vehicles** (`list_vehicles`): name, VIN, make, model, year, licence plate, tags and outside ids.
- **Read vehicles' stats** (`vehicle_stats`): the latest of up to three readings for every vehicle (or those named) -
  `obdOdometerMeters`, `gpsOdometerMeters` (when the engine gives none), `obdEngineSeconds`, `fuelPercents`, `gps`,
  `faultCodes`, ... - each as `{time, value}`.
- **Get a route** (`get_route`): its driver, vehicle and stops, each with its address, `scheduledArrivalTime`, `eta`,
  `state` and `liveSharingUrl`.
- **Get an address** (`get_address`) and **Get a contact** (`get_contact`): a stop's saved address with the contacts
  linked to it, and a contact's name, phone and email.

## Triggers

- **An event** (`event`): each event of the types the workflow lists - `RouteStopEtaUpdated`, `RouteStopArrival`,
  `RouteStopDeparture`, `RouteStopEarlyLateArrival`, `GeofenceEntry`, `EngineFaultOn`, `FormSubmitted`, ... The run's
  value is Samsara's event: `eventId`, `eventType`, `eventTime` and `data` (for a route stop, `route` and
  `routeStopDetails` with its `eta`). Turning the workflow on adds a webhook for its address (`POST /webhooks`) with a
  random token in a custom header (`X-Webhook-Token`) that each delivery must carry; turning it off deletes it.

## Not done

- **Samsara's own signature** (`X-Samsara-Signature`): it is keyed with the webhook's secret read from Base64, which
  the trigger cannot do, so the trigger checks its own token instead.
- Drivers, hours of service, safety events, documents, creating and changing routes, and the stats feed.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - vehicles over two pages, odometers
in the EU region, a route with a stop, an address and its contact, a refusal in Samsara's shape, and the event trigger
registered, taken away, run and refused.

```sh
openduct app check apps/samsara --bar 80
openduct app test apps/samsara
```
