# Billbee

Orders from every shop and marketplace in [Billbee](https://www.billbee.io): orders and products listed and
looked up, a product's stock set, an order shipped with a label, and orders, products and customers searched.

## Source

Written by hand from Billbee's API description ("Billbee API" V1) at <https://app.billbee.io/swagger/docs/v1>,
shown at <https://app.billbee.io/swagger/ui/index>, read on 2026-12-19. Labels and descriptions are our own words.

## Signing in

Billbee asks three things of every request:

- an **API key** that names the application. Billbee gives one on request (the form is linked from its API
  description);
- the account's **user name** and its **API password**, set where the API is switched on in the account's
  settings. They are sent as HTTP basic authentication, the key in `X-Billbee-Api-Key`.

## Actions

Billbee wraps every answer as `{Data, Paging, ErrorMessage}`; the steps give what is in `Data`. Lists follow
`Paging`, 250 a page, up to 2,500 records.

- **List orders** (`list_orders`): by order date, change date, state, shop or tag.
- **Look up an order** (`get_order`): by its Billbee id. Billbee allows 6 reads of one order a minute.
- **List products** (`list_products`).
- **Set a product's stock** (`update_stock`): `sku` and `new_quantity` are required; the quantity is the whole
  amount in stock, not a change.
- **Ship an order with a label** (`create_shipment`): `LabelDataPdf` is the label, a PDF in Base64.
- **Search orders, products and customers** (`search`).

## Limits

- Billbee allows 2 requests a second for each address; beyond that it answers 429 with how long to wait, and the
  request is sent again.
- There is nothing light for Check to ask, so a credential is checked by its first use.
- Making and changing orders, an order's state and tags, invoices, customers, shipping providers, webhooks and
  cloud storage are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (orders over two pages) and a refusal (400, in the description's
answer shape; the words are an example), with made-up data shaped as the description's schemas.

```sh
openduct app check apps/billbee --bar 80
openduct app test apps/billbee
```
