# Homebox

Your own [Homebox](https://homebox.software) home inventory: items found and read with their purchase and warranty
details, items added, and a run for each new item.

## Source

Written by hand from Homebox's API description at release v0.27.1 (`backend/app/api/static/docs/swagger.json` in
github.com/sysadminsmedia/homebox, read 2026-12-04). From v0.27 items and locations are both "entities"
(`/api/v1/entities`); older Homeboxes (`/api/v1/items`) are not covered. Labels and descriptions are our own words.

## Signing in

**Your Homebox's address and an API key**: in Homebox, your profile → **API keys** → create one, and copy the token
shown (it is shown once). Sent as a bearer token.

## Actions

- **Find items** (`list_items`): by a search (`q`) over names, descriptions, serial and model numbers, makers, notes,
  tags and custom fields (`#000-012` for one asset id) - or all - newest first unless said, every page (up to
  2,500). The list gives no warranty dates: read each item with **Get an item** for those.
- **Get an item** (`get_item`): maker, model and serial numbers, `location`, `purchaseDate`, `purchaseFrom`,
  `purchasePrice`, `warrantyExpires`, `lifetimeWarranty`, `warrantyDetails`, notes, custom fields and tags.
- **Add an item** (`create_item`): name, description, quantity, maker, model number, location id and tag ids.

## Triggers

- **A new item** (`new_item`): Homebox sends no webhooks, so it is asked every 15 minutes (unless the workflow says)
  for the newest items; each one not seen before starts a run. The first poll notes what is there and runs nothing.

## Not done

- Changing, moving and deleting items, attachments, labels, maintenance entries and the asset-id label maker.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - items over two pages, one item
with its warranty, one added, one placed in a location that is not there, and a poll that finds one new item.

```sh
openduct app check apps/homebox --bar 80
openduct app test apps/homebox
```
