# InvenTree

Your own [InvenTree](https://inventree.org), the open-source inventory system: parts found - by words, category, or
those below their minimum stock - read and changed, the suppliers' parts for each, and the suppliers with their
email address.

## Source

Written by hand from InvenTree's API documentation, <https://docs.inventree.org/en/stable/api/> (authentication with
a token), and its OpenAPI description (the inventree/schema repository, API version 570 - the same one each InvenTree
serves at `/api/schema/`), read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

- **Address**: your InvenTree's, such as `https://stock.example.com`.
- **Access token**: in InvenTree, your user settings → **Security** → generate a token (it is shown once). It acts
  with your roles: reading parts and companies, and changing parts for `update_part`. Sent as
  `Authorization: Token ...`.

## Actions

- **Find parts** (`list_parts`): by words (name, IPN, description, keywords, supplier SKU), category, active,
  purchaseable, or `low_stock` - those with a minimum stock whose stock in hand is below it. Each has `in_stock`,
  `minimum_stock`, `ordering` (on order) and `units`. Up to 1,000.
- **Get a part** (`get_part`).
- **Change a part** (`update_part`): name, IPN, description, keywords, minimum stock, link, active.
- **Find suppliers' parts** (`list_supplier_parts`): for a part, of a supplier, or the primary one - each with the
  `SKU`, `pack_quantity`, `link` and the supplier (`supplier_detail`: id and name).
- **Find companies** (`list_companies`) and **Get a company** (`get_company`): with `email`, `phone`, `contact` and
  `website`.

## Not done

- Stock items and locations, purchase, sales and build orders, BOMs, attachments and labels. InvenTree's events
  reach other systems only through plugins installed on the server, so there is no trigger here: a schedule with
  **Find parts** (`low_stock: true`) does the same for low stock.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up parts - the parts below their minimum
stock, one part read and changed, its suppliers' parts, the suppliers, one supplier, and a token not valid.

```sh
openduct app check apps/inventree --bar 80
openduct app test apps/inventree
```
