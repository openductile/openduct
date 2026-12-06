# Smartcar

Connected cars through [Smartcar](https://smartcar.com): the vehicles connected to your application with their owners
and the health of each connection, a vehicle's make and model, its signals - battery charge and range, whether it is
plugged in or charging, odometer, location, fuel and the rest - charging started and stopped, doors locked and
unlocked, and a run for each vehicle connected or whose connection changes.

## Source

Written by hand from Smartcar's Vehicle API v3 description, <https://smartcar.com/docs/specs/full-vehicle.yaml>
("Smartcar Vehicle API (Complete)" 3.0.0), its "Application Access Token" and "Making API Requests" pages
(<https://smartcar.com/docs/api-reference/authorization/request-access-token.md>,
<https://smartcar.com/docs/getting-started/how-to/making-api-requests.md>) and its webhook pages
(<https://smartcar.com/docs/integrations/webhooks/callback-verification.md>), all read on 2026-12-04. Labels and
descriptions are our own words.

## Signing in

**Your application's API credentials**: in the Smartcar Dashboard, your application → **API Credentials**: the
client ID and client secret. An hour's access token is asked for with them (the client credentials grant) and asked
for again when it runs out. Vehicle owners connect their cars through Smartcar Connect, as Smartcar's pages say; each
connection gives the owner's user id, which reading a vehicle's signals and sending it commands need.

## Actions

- **List connected vehicles** (`list_connections`): all, an owner's, a vehicle's, or by the connection's health
  (`ACTIVE`, `DEGRADED`, `DISABLED` - the owner must sign in again), live or simulated; up to 1,000.
- **Get a vehicle** (`get_vehicle`): make, model, year and powertrain.
- **Read a vehicle's signals** (`read_signals`) and **Read one signal** (`read_signal`): each signal's code, value,
  unit, whether it could be read (`SUCCESS`, `ERROR`, `UNAVAILABLE`) and when - such as
  `tractionbattery-stateofcharge` (percent), `tractionbattery-range` (km), `charge-ischargingcableconnected`,
  `charge-ischarging`, `odometer-traveleddistance`.
- **Start charging** (`start_charging`), **Stop charging** (`stop_charging`), **Lock the doors** (`lock_doors`) and
  **Unlock the doors** (`unlock_doors`): each gives the command's state, `SUCCESS` or `PENDING` while the car answers.

## Triggers

- **A vehicle connected, or its connection's health changed** (`connection`): the connections are read every 15
  minutes; one not seen before, or whose health changed, starts a run.

## Not done

- Smartcar's webhooks: their address check (the `VERIFY` event) must be answered with an HMAC-SHA256 of a challenge,
  made with the application's management token, which a trigger's answer cannot make yet; so the trigger asks.
- Charge limits, charge ports, charge schedules, navigation, vehicle settings, battery capacity interactions,
  removing connections and users, and reading a command's state again.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - connected vehicles over two pages
and by health, a vehicle, its signals and one signal read, charging started and stopped, doors locked and unlocked, a
refusal in Smartcar's words, and the trigger's first poll and a later one where a new vehicle and a connection that
needs signing in again each run.

```sh
openduct app check apps/smartcar --bar 80
openduct app test apps/smartcar
```
