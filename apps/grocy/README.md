# Grocy

Your own [Grocy](https://grocy.info), for the pantry and household: what is in stock, what is due soon, overdue,
expired or below its minimum, stock added and used, products put on the shopping list, and a run when a product
becomes due.

## Source

Written by hand from Grocy's OpenAPI description (`public/openapi/grocy.openapi.json` in github.com/grocy/grocy,
read 2026-12-04; each Grocy shows it at `/api`, as the demo does at <https://demo.grocy.info/api>). Labels and
descriptions are our own words.

## Signing in

**Your Grocy's address and an API key**: in Grocy, the user menu → **Manage API keys** → **Add**. Sent as the
`GROCY-API-KEY` header.

## Actions

- **What is due soon, overdue or expired** (`due_soon`): `due_products` (due within `due_soon_days`, 5 when empty),
  `overdue_products` (past their best-before date), `expired_products` (past their use-by date), each with
  `product_id`, `amount`, `best_before_date` and `product.name`; and `missing_products` (below their minimum, with
  `amount_missing`).
- **What is in stock** (`list_stock`): every product in stock, with its amount, amount opened and next due date.
- **Add to stock** (`add_stock`): an amount bought or made, with its due date, price and location.
- **Use up stock** (`consume_stock`): an amount used, or thrown away (`spoiled`).
- **Put on the shopping list** (`add_to_shopping_list`): a product, an amount and a note, on a list (the default one,
  id 1, when none is given).

## Triggers

- **A product due soon, overdue or expired** (`product_due`): Grocy sends no webhooks, so it is asked every hour
  (unless the workflow says); each product that has become due soon, overdue or expired runs once - again when its
  due date changes - with `state` (`due`, `overdue` or `expired`), `product_id`, `name`, `amount` and
  `best_before_date`. The first poll notes what is there and runs nothing.

## Not done

- Products, locations and quantity units changed, chores, batteries, tasks, recipes and barcodes.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - what is due, the stock, milk
added, a yoghurt thrown away, eggs put on the list, more used than is in stock, and a poll that finds milk due.

```sh
openduct app check apps/grocy --bar 80
openduct app test apps/grocy
```
