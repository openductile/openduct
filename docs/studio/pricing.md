# Pricing rules and quotes

A shop's prices are rarely price times quantity. There is *leve 3 pague 2* (take 3, pay 2), 5% off for Pix, free
delivery in some postcodes over an amount. Written as `if` steps, every promotion is a change to the workflow. And a
customer who asked at two o'clock and confirms at eight must be charged what they were told, whatever the
promotions have done since.

So the rules live in a **data table the business edits**, a **`price` step** applies them in a fixed order and says
how the total came about, and every price it gives can be **kept as a quote** that is honoured until it expires.

```yaml
- name: priced
  price:
    items: "{{ steps.cart.items }}"        # [{sku, qty, unit_price, name, category, tags}]
    rules: { table: price_rules }          # or a list of rules written here
    payment: "{{ value.payment }}"         # pix, card ...
    delivery: "{{ value.cep }}"            # a postcode, or {postcode, band}
    customer: { group: "{{ steps.customer.group }}" }
    money: "R$ 1.234,56"                   # how 1234.56 is written
    timezone: America/Sao_Paulo            # the clock the rules' dates are on
    quote: { table: quotes, keep: 24h, key: "{{ value.from }}", id: "{{ value.quote_id }}" }
```

`unit_price` comes from wherever prices are true at that moment - the shop's system, an ERP, a sheet - looked up by
a step before this one. The step prices; it does not look prices up, and no model is asked.

## The rules table

A data table ([data tables](data-tables.md)) with these columns. People edit it like any other table, and a new
promotion is a new row.

| Column | Type | What it holds |
|---|---|---|
| `name` | text | The rule's name, as the customer reads it in the breakdown. No two rules share one |
| `kind` | text | What it does: see below |
| `value` | JSON | The kind's numbers |
| `applies_to` | text or JSON | `all` (or empty); `sku: A1, B2`; `category: vitamins`; `tag: promo` - or `{skus: [...]}`, `{categories: [...]}`, `{tags: [...]}` |
| `when` | JSON | The cart it needs: any of `payment`, `postcode`, `band`, `customer_group`, `cart_total_min`, `quantity_min` |
| `active` | boolean | `false` switches it off. On unless it says |
| `from`, `until` | text or date and time | When it holds: from its start, before its end. `2026-12-01 18:00` is on the step's `timezone`; `2026-12-01T18:00:00-03:00` says its own |
| `stacks` | boolean | `true`: it combines with the others. Off unless it says |
| `priority` | number | Higher first. 0 unless it says |

Only `name` and `kind` (with its `value`) are needed. A JSON column may also be a text column holding JSON.

| `kind` | `value` | What it does |
|---|---|---|
| `buy_x_pay_y` | `{x: 3, y: 2}` | Of every 3 units, 1 is free |
| `percent_off` | `{percent: 10}` | 10% off each unit it applies to; with `per: cart`, off the whole cart |
| `amount_off` | `{amount: 2}` | 2 off each unit; with `per: cart`, off the whole cart |
| `fixed_price` | `{price: 9.90}` | Each unit at this price, when that is less |
| `tiered` | `{tiers: [{min_qty: 3, percent: 5}, {min_qty: 10, price: 8}]}` | Quantity breaks: the highest one reached |
| `payment_adjust` | `{percent: -5}` | A percentage of the goods for a way of paying (`when: {payment: pix}`): below zero a discount, above a surcharge |
| `delivery_fee` | `{fee: 8, free_over: 100}` | What delivery costs; free once the goods reach `free_over` |
| `minimum_order` | `{amount: 30}` | The least the goods must come to |

**Postcodes** in `when.postcode` are a range, `{from: "01000-000", to: "05999-999"}` - compared by their digits, so
it works for CEP, ZIP and PIN codes - or a prefix, `{prefix: "SW1"}`, for codes with letters. A list of these covers
several stretches.

A rule that does not read - a percentage over 100, `x` not more than `y`, a range whose start is after its end, an
unknown kind - fails the run by the rule's name, before anything is priced. Two delivery rules, both on, whose
postcodes overlap still price (the lower fee is charged), and the result says so in `rule_warnings`.

## The order

1. **Each line's rules:** `buy_x_pay_y`, `fixed_price`, `tiered`, and `percent_off` and `amount_off` per unit.
2. **The cart's rules:** `percent_off` and `amount_off` with `per: cart`, off the goods.
3. **The way of paying:** `payment_adjust`, on what is left.
4. **Delivery:** the lowest fee among the rules that cover where it goes, free over its amount. Only when
   `delivery` is given.
5. **The minimum order** is held against the goods. The step says whether it is met; it does not refuse the cart.

**Which rules apply.** At each place, of the rules that do not stack, the one **best for the customer** - the
largest discount, the lowest adjustment - applies. A tie goes to the higher `priority`, then to the name that comes
first in the alphabet. Then every rule that `stacks` applies, highest priority first, each on what the ones before
left. A discount never takes a line or the cart below zero.

**Money** is exact decimals, never floating point. A line's amount (unit price times quantity) and each discount
are rounded to the currency's smallest unit as they are worked out, a half away from zero, so the lines add up to
the total to the cent. `money` shows how amounts are written: `"R$ 1.234,56"`, `"1,234.56"`, `"¥1,234"` (no cents:
amounts are rounded to whole units).

## What it gives

```json
{
  "lines": [
    { "sku": "DIP-500", "name": "Dipirona 500mg", "qty": 3, "unit_price": 12.9, "gross": 38.7,
      "discounts": [{ "rule": "Leve 3 pague 2", "amount": 12.9 }], "total": 25.8 },
    { "sku": "VIT-C", "name": "Vitamina C", "qty": 1, "unit_price": 24.5, "gross": 24.5, "discounts": [], "total": 24.5 }
  ],
  "subtotal": 50.3, "cart_discounts": [], "goods": 50.3,
  "payment": { "method": "pix", "adjustment": -2.52, "rules": [{ "rule": "Pix -5%", "amount": -2.52 }] },
  "delivery": { "fee": 8, "free": false, "rule": "Entrega" },
  "total": 55.78, "total_text": "R$ 55,78",
  "applied": ["Leve 3 pague 2", "Pix -5%", "Entrega"],
  "breakdown": "3 x Dipirona 500mg: R$ 38,70\n  Leve 3 pague 2: -R$ 12,90\n1 x Vitamina C: R$ 24,50\nPix -5%: -R$ 2,52\nEntrega: R$ 8,00\nTotal: R$ 55,78"
}
```

That is the Brazilian example: *leve 3 pague 2* on one product, Pix at 5% off, delivery of R$ 8 in a CEP range
(free from R$ 100 of goods). `breakdown` is text to send as it is. Where no delivery rule covers the postcode,
`delivery` is `{fee: null, covered: false}`: the step never charges nothing by guessing. A `minimum_order` that
holds adds `minimum_order: {rule, amount, met, short_by}`.

## Quotes

With `quote:`, each price is kept as a row of a data table, and the result has its `quote_id`.

- **The table** has the columns `quote_id` (text) and `snapshot` (JSON); with an `expires` column (date and time),
  that is filled too. A row is written once and never changed or taken away by the step: the table is the
  business's own log of every price it quoted.
- **`keep`** is how long a quote holds: `24h` unless it says, from 1 minute to 90 days.
- **`id`** asks for a quote again. Before it expires, the step gives the snapshot back as it was -
  `from_quote: true` - whatever prices and rules have done since: place the order from these amounts. After it has
  expired, or when there is no such quote, the cart is priced afresh, a new quote is kept, and the result says
  `expired: true`, so the customer can be shown the new price before they confirm.
- **`key`** is the conversation the quote is for (a phone number, a chat's id). Only a hash of it is kept, and a
  quote is given back only to the conversation it was made for.
- **The snapshot** holds the lines, every amount, the rules applied with each rule's version (when its row was
  last changed, in `applied_versions`), when it was made and when it expires. It holds no phone number and no
  name.

A test run and a preview price the cart and keep no quote; the step's record says so. An installation that keeps
nothing has no data tables: there, write the rules in the workflow (`rules:` as a list) and keep no quotes.

## Not yet

- A rules editor in the studio that checks a rule as it is saved: today the table is edited as any data table, and
  the step's run says what does not read.
- Installments, and delivery by distance.
