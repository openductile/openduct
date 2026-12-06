# Cin7 Core

Inventory in [Cin7 Core](https://www.cin7.com) (once DEAR Inventory): stock on hand, allocated and available at each
location, products with their reorder points and suppliers, sales, and its events (a sale order authorised, a payment
received, a purchase received) as they happen.

## Source

Written by hand from Cin7 Core's API v2 reference, its API Blueprint at <https://dearinventory.docs.apiary.io>, read on
2026-12-04: the `api-auth-accountid` and `api-auth-applicationkey` headers, pagination (`Page`, `Limit` up to 1,000,
`Total`), Product (with `IncludeReorderLevels`), Product Availability (`/ref/productavailability`), Sale List,
Webhooks (`POST` and `DELETE /webhooks`, `ExternalHeaders`, the payload examples), the status codes and the error
model (`[{ErrorCode, Exception}]`). Labels and descriptions are our own words.

## Signing in

**An account id and API application key**: in Cin7 Core, the API setup page (
<https://inventory.dearsystems.com/ExternalAPI>) → add an application; copy the account id and the key. Each company
has its own account id. Cin7 Core allows 60 calls a minute for each application; a list reads up to 1,000 lines a
call.

## Actions

- **List stock levels** (`list_stock`): each product at each location - `OnHand`, `Allocated`, `Available`,
  `OnOrder`, `StockOnHand`, `InTransit`, `NextDeliveryDate` - by location, category, SKU or name.
- **List products** (`list_products`): SKU, name, category, status, `MinimumBeforeReorder` (the reorder point) and
  `ReorderQuantity`, and, when asked, `ReorderLevels` (the same by location) and `Suppliers`.
- **Get a product** (`get_product`): one product by its id, with its reorder levels and suppliers.
- **List sales** (`list_sales`): by status, changed or made since a time, or by words (an order number, a customer),
  with their order, payment, shipping and fulfilment statuses.

## Triggers

- **An event** (`event`): each event of one type - `Sale/OrderAuthorised` unless the workflow says another
  (`Sale/Created`, `Sale/FullPaymentReceived`, `Sale/ShipmentAuthorised`, `Purchase/StockReceivedAuthorised`,
  `Product/Updated`, `Customer/Updated`, ...). The run's value is what Cin7 Core sends: the sale's `SaleID`,
  `SaleOrderNumber` and `EventType` (some types add the customer); read the rest with the actions. Turning the workflow
  on adds a webhook of that type for its address (`POST /webhooks`), with a random token in an extra header
  (`X-Webhook-Token`) that each delivery must carry; turning it off deletes it.

## Not done

- `Stock/AvailableStockLevelChanged`, whose deliveries are a list of stock lines with no event type: use
  `list_stock` on a schedule instead.
- Creating or changing products, sales and purchases; customers, suppliers, stock transfers and adjustments.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - stock at a warehouse over two
pages, products with reorder levels and suppliers, one product, back-ordered sales, a refusal in the shape of Cin7
Core's error model, and the event trigger registered, taken away, run and refused.

```sh
openduct app check apps/cin7_core --bar 80
openduct app test apps/cin7_core
```
