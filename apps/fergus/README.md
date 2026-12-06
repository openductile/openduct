# Fergus

Jobs and quotes in [Fergus](https://www.fergus.com), the job management software for plumbers, electricians and other
trades: quotes by status, jobs with their site address and contact, new jobs, and each quote a customer accepts.

## Source

Written by hand from the Fergus API reference, <https://api.fergus.com/docs> (its OpenAPI description,
`/docs/json`), and Fergus's help article on personal access tokens
(<https://help.fergus.com/en/articles/14605426-fergus-api-personal-access-tokens-pats>), read on 2026-12-04: the
token as a bearer token, `GET /jobs/quotes`, `/jobs/quotes/{quoteId}`, `GET /jobs`, `/jobs/{jobId}`, `POST /jobs`,
the `{result, data}` answer and the `{error, message, statusCode}` refusal. Labels and descriptions are our own words.

## Signing in

**A personal access token**: in Fergus, **Settings** → **Integrations** → **Fergus API** → **Generate PAT** (an Admin
or Full User). The token is shown once and lasts 365 days; it stops working when its user is removed or downgraded.
(Fergus's OAuth sign-in is for applications Fergus has registered.) Fergus allows 100 requests a minute per company.

## Actions

- **List quotes** (`list_quotes`): from every job, by `status` (`accepted`, `declined`, `published`, `emailSent`,
  `draft`, ...) and changed or made since a time, the latest change first; each with `jobId`, `jobNo`, `title`,
  `acceptedAt`, `acceptedBy` and `totals` (`subTotal`, `discount`, `gst`, `total`); up to 100.
- **Get a quote** (`get_quote`): one quote with its sections and line items.
- **List jobs** (`list_jobs`): by status (`Active`, `Quote Sent`, `Completed`, ...), type, job number or words in them,
  newest first; up to 100.
- **Get a job** (`get_job`): its number, description, status, customer, `siteAddress` (`address1`, `addressSuburb`,
  `addressCity`, `addressRegion`, `addressPostcode`, `addressCountry`) and main contact.
- **Add a job** (`create_job`): a Quote, Estimate or Charge Up job for a customer and site, or a draft.

## Triggers

- **A quote accepted** (`quote_accepted`): Fergus sends no webhooks, so accepted quotes are asked for every five minutes
  (those changed in the two days before each poll; each runs once). The run's value is the quote; **Get a job** with
  its `jobId` gives the site address. The first poll notes what is there and runs nothing.

## Not done

- Lists past their first 100, job phases, invoices, customers, sites and contacts, calendar events, time entries,
  stock and price books.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - accepted quotes listed and one
read, active jobs listed, a job read and one added, a missing job refused in Fergus's words, and accepted quotes asked
for.

```sh
openduct app check apps/fergus --bar 80
openduct app test apps/fergus
```
