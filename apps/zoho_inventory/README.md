# Zoho Inventory

[Zoho Inventory](https://www.zoho.com/inventory/): items and their stock - low stock found, items added and changed -,
customers and suppliers, and purchase orders raised to a supplier.

## Source

Written by hand from Zoho Inventory's API v1 reference, <https://www.zoho.com/inventory/api/v1/>, read on
2026-12-04: Introduction (the API domain of each data center, `organization_id`, GET /organizations, errors as
`{code, message}`), Items, Contacts and Purchase Orders. Labels and descriptions are our own words.

## Signing in

**Sign in with Zoho**, one sign-in per data center: United States (`zoho_inventory`), Europe (`zoho_inventory_eu`),
India (`_in`), Australia (`_au`), Japan (`_jp`), Canada (`_ca`), Saudi Arabia (`_sa`) and China (`_cn`) - the one
the Zoho account is in. Whoever adds the credential registers a server-based client at <https://api-console.zoho.com>
with the callback address shown in the credential's form as its redirect URI, and types its client id and secret into
the credential. Signing in asks for `ZohoInventory.items.ALL`, `contacts.READ`,
`purchaseorders.CREATE` and `settings.READ`, and keeps the default organization's id; each action takes another
organization's id when given.

## Actions

- **List items** (`list_items`): `filter_by` `Status.Lowstock` gives those at or below their reorder level; each
  with its SKU, prices, stock on hand, reorder level and preferred supplier (`vendor_id`, `vendor_name`).
- **Get an item** (`get_item`), **Add an item** (`create_item`) and **Change an item** (`update_item`).
- **List contacts** (`list_contacts`) and **Get a contact** (`get_contact`): customers and suppliers
  (`contact_type` `vendor`), with their email and contact persons.
- **Raise a purchase order** (`create_purchase_order`) to a supplier, numbered by Zoho Inventory.

## Not done

Sales orders, invoices, packages and shipments, item groups, composite items, warehouses and locations, stock
adjustments and transfers, and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action and a refusal. Zoho's
pages do not show the `page_context` of a list's answer: pages follow its `has_more_page`, as Zoho's other finance apps
answer.

```sh
openduct app check apps/zoho_inventory --bar 80
openduct app test apps/zoho_inventory
```
