# Clover

A [Clover](https://www.clover.com/) point of sale: orders with their lines, inventory items, customers, employees
and the merchant's details, listed and read; an inventory item or an empty order added.

## Source

Written by hand from Clover's developer documentation, <https://docs.clover.com/dev/reference>, read on 2026-12-19:
the Platform API operations Gets a list of orders, Get a single order, Create custom orders, Get all inventory items,
Create an inventory item, Get a list of customers, Get all employees and Get a single merchant, and the guides
Clover developer environments, Add pagination requests, Apply filters to API requests, Use expandable fields for
API responses, Work with API usage and rate limits, Status codes and errors reference and Create merchant-specific
API token. Labels and descriptions are our own words.

## Signing in

**An API token**, one sign-in for each of Clover's addresses: North America (`clover`, `api.clover.com`), Europe
(`clover_eu`, `api.eu.clover.com`), Latin America (`clover_la`, `api.la.clover.com`) and the sandbox
(`clover_sandbox`, `apisandbox.dev.clover.com`). The credential holds:

- **The API token**: a merchant's own token, made in the Merchant Dashboard under **Settings** > **View all
  settings** > **Business Operations** > **API tokens** (Clover's guide describes it for test merchants). It is sent
  as a bearer token and reaches what its permissions allow.
- **The merchant id** (`mId`), which every address carries.

An OAuth access token of an app of your own works as the token too, but it expires and this app does not renew it:
see Not done.

## Actions

- **List orders** (`list_orders`): `filter` takes one filter or a list (`createdTime>=1796083200000`,
  `state=locked`); times are milliseconds since 1970 and amounts cents. Each order comes with its lines
  (`expand` is `lineItems` unless said; three expansions at most). A search by `createdTime`,
  `state`, `total`, `title`, `note`, `payType`, `deletedTime` and some others reaches the last 90 days only.
- **Get an order** (`get_order`): one order with its lines.
- **Create an order** (`create_order`): an empty order (title, note, state). Give `state` `open`: an order with
  no state is hidden in Clover's screens. Clover's operation takes no lines.
- **List inventory items** (`list_items`) and **Create an inventory item** (`create_item`).
- **List customers** (`list_customers`): emails and phone numbers come only with `expand`
  (`emailAddresses,phoneNumbers`). **List employees** (`list_employees`). **Look up the merchant** (`get_merchant`).

What `expand` brings comes as Clover's examples show it, a record holding the list: `lineItems.elements`,
`emailAddresses.elements`. (The operations' schemas write these as plain lists; the guides' example answers wrap
them.)

## Limits

- Lists are read 100 at a time (items 1,000, the most Clover allows) by `offset`, up to 10 pages.
- 16 requests a second for each token and 5 at once; past that 429, sent again after `retry-after` (up to a minute,
  three times).

## Not done

- Signing in at Clover (its v2 OAuth): Clover renews a token at another address than the one that gives it
  (`/oauth/v2/refresh`, with `client_id` and `refresh_token` as JSON and no grant type) and says when a token ends
  as a time (`access_token_expiration`), which the app format's `oauth2` does not express.
- Lines added to an order, atomic orders, payments, refunds, categories, modifiers, tax rates, stock changes,
  customers and employees added or changed, shifts, and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (2026-12-19): `tests/`, with made-up data in the shapes of the documentation's
examples - each action, two regions' addresses, and an unauthorized refusal (`{message}`, as Clover's status codes
page shows it).

```sh
openduct app check apps/clover --bar 80
openduct app test apps/clover
```
