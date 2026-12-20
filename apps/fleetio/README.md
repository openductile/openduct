# Fleetio

Fleetio fleet management: vehicles listed and looked up, service and fuel entries recorded, and service reminders,
issues and contacts listed.

## Source

Written by hand from Fleetio's API description (OpenAPI, "Fleetio Developer API" 2025-05-05,
https://developer.fleetio.com/schemas/2025-05-05.yaml, read 2026-12-19). Labels and descriptions are our own words.

## Signing in

- **API key** and **Account-Token**: both at https://secure.fleetio.com/api_keys. The key is sent as
  `Authorization: Token <key>`, the account token in `Account-Token`.

## Actions

Every list follows Fleetio's cursor, 100 a page, up to 2,000 records.

- **List vehicles** (`list_vehicles`): not archived ones; by a name (holding the words), a VIN, a plate, a group or
  a status. What Check asks.
- **Look up a vehicle** (`get_vehicle`).
- **Record a service entry** (`create_service_entry`): Fleetio requires the vehicle, `completed_at` and the meter's
  reading then (`meter_value`). A `total_amount` you give is kept as given (`manual_total_amount`), not worked out
  from the subtotals.
- **Record a fuel entry** (`create_fuel_entry`): Fleetio requires the vehicle, `date` and the meter's reading. The
  volume goes in the vehicle's own unit - `us_gallons`, `uk_gallons` or `liters` - and Fleetio ignores the others.
  There is no total to give: Fleetio works it out from the volume and `price_per_volume_unit`.
- **List service reminders** (`list_service_reminders`): one vehicle's, or only `overdue`, `due_soon`, `snoozed`
  or `ok` ones.
- **List contacts** (`list_contacts`): by email, last name or group.
- **List issues** (`list_issues`): one vehicle's, or of one state.

## Limits

- A meter reading far from the vehicle's last one is refused by Fleetio's own checks; marking an entry void, a
  service entry's line items and tasks, work orders, inspections, parts and equipment are not done.
- Amounts and meter values come back as Fleetio gives them: some as numbers, some as text (`"108043.0"`).

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (vehicles over two pages by cursor) and two refusals (401, and 422
with words by field, the description's own example), with made-up data shaped as the description's schemas.

```sh
openduct app check apps/fleetio --bar 80
openduct app test apps/fleetio
```
