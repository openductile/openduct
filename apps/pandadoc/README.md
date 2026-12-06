# PandaDoc

Quotes and proposals in [PandaDoc](https://www.pandadoc.com/): drafted from a template with their prices, read back
once signed, and the product catalogue searched.

## Source

Written by hand from PandaDoc's API reference, <https://developers.pandadoc.com/>, read on 2026-12-04: API Key
Authentication (`Authorization: API-Key <key>`), Create Document from a template (`template_uuid`, `recipients`,
`tokens`, `pricing_tables` with `data_merge` and the column names Name, Description, SKU, Price, QTY, Discount,
`metadata`, `tags`, `owner`), Get Document Details, Search Catalog Items (`/public/v2/product-catalog/items/search`,
`has_more_items`), the webhook events reference, and the `{type, detail}` refusals. Labels and descriptions are our
own words.

## Signing in

**An API key**: in PandaDoc, **Dev Center** → **Configuration** → generate a key - a Sandbox key to try things, a
Production key for real documents. The key acts as the user who made it, with their role.

## Actions

- **Draft a document from a template** (`create_document`): recipients by the template's role, variables (tokens such
  as `Client.Company`), pricing table rows, metadata, tags and the owner. It stays a draft for a person to look over
  and send; PandaDoc finishes making it a few seconds later (`document.uploaded`, then `document.draft`).
- **Get a document's details** (`get_document`): status, recipients, variables, fields, pricing, grand total,
  metadata and dates.
- **Search the product catalogue** (`search_catalog`): title, SKU, price and currency of each matching item, every
  page.

## Starting a workflow from PandaDoc

PandaDoc signs its webhooks with a `signature` added to the address, which this app's triggers cannot check. A
workflow started by PandaDoc uses a plain webhook trigger instead: in **Dev Center** → **Webhooks**, add the
workflow's address with `?token=<the workflow's token>` at its end, and pick the events (such as
`document_state_changed`). PandaDoc posts a list of events, each with `event` and `data` (the document, as Get a
document's details gives it).

## Not done

- Sending documents, signing sessions, uploads, folders, templates, recipients and fields.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a quote drafted with one priced
row, a signed quote's details, the catalogue over two pages, and two refusals (a wrong role, field by field; a wrong
key).

```sh
openduct app check apps/pandadoc --bar 80
openduct app test apps/pandadoc
```
