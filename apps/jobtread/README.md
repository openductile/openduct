# JobTread

Jobs, customers and documents in [JobTread](https://www.jobtread.com), the construction management software:
estimates and change orders with their cost items, invoices and orders, and each document a customer approves.

## Source

Written by hand from JobTread's API documentation, <https://app.jobtread.com/docs>, and the schema its API Explorer
reads (`POST https://api.jobtread.com/pave` with `{"query": {"schema": {}}}`), both read on 2026-12-04: Pave queries
sent to `/pave` with the grant key in `query.$.grantKey`, each field chosen with `{}`, `where`, `sortBy` and `size` on
lists, `currentGrant.organization`, `document` (`type`, `status`, `price`, `priceWithTax`, `costItems`, `job`,
`account`), `job` and `account`, and refusals as plain text. Labels and descriptions are our own words.

## Signing in

**A grant key**: in JobTread, the grant management page (`app.jobtread.com/profile/grants`) → create a grant; its key
(it starts with `grant_`) is shown once. A key unused for three months runs out. The key goes in each request's body,
as JobTread's API asks.

## Actions

- **Find documents** (`find_documents`): estimates and change orders (`customerOrder`, the default), invoices
  (`customerInvoice`), purchase orders (`vendorOrder`), bills (`vendorBill`) and bid requests, by `status` (`draft`,
  `pending`, `approved`, `denied`) and job, newest first; each with `number`, `price`, `tax`, `priceWithTax`,
  `balance`, `includeInBudget`, `job` and `account`; the first 100.
- **Get a document** (`get_document`): one document with its `costItems` (`name`, `description`, `quantity`, `unit`,
  `unitPrice`, `price`, `unitCost`, `cost`, `isTaxable`, `costCode`), the job's address and the customer.
- **Find jobs** (`find_jobs`): by name or number, newest first, each with its location and customer; the first 100.
- **Find customers** (`find_customers`): customers (or vendors) by name, with their primary contact; the first 100.

## Triggers

- **A document approved** (`document_approved`): every five minutes, the 100 newest approved estimates and change
  orders (or another kind named) are asked for; each one not seen before is read in full (**Get a document**) and runs
  once. The first poll notes what is there and runs nothing. JobTread's webhooks are made in its own pages (**Settings**
  → **Integrations** → **Webhooks**) and carry no signature to check, so approvals are asked for instead.

## Not done

- Creating and changing jobs, customers, documents and cost items, tasks, daily logs, time entries, files, payments
  and custom fields; lists past their first 100.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a job's approved estimates, an
estimate with its cost items, a job found by number, a customer found by name, an expired key refused in JobTread's
words, and an approved estimate asked for and read in full.

```sh
openduct app check apps/jobtread --bar 80
openduct app test apps/jobtread
```
