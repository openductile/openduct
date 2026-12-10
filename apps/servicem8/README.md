# ServiceM8

Jobs in [ServiceM8](https://www.servicem8.com/), the field service app: listed, read, created and updated, with their
materials, contacts, client and notes, and jobs as they are completed.

## Source

Written by hand from ServiceM8's developer pages, read on 2026-12-04 (<https://developer.servicem8.com/llms.txt> and
the pages it lists): authentication (the `X-Api-Key` header; OAuth 2.0 for development partners), filtering (`$filter`
with `eq`, `ne`, `gt`, `lt` and `and`), pagination (`cursor=-1`, then the `x-next-cursor` header), and the reference
pages for jobs (`job.json`, the new record's uuid in the `x-record-uuid` header), job materials, job contacts, clients
(`company`) and notes, each with its OAuth scope. Refusals come as `{errorCode, message}`. Labels and descriptions are
our own words.

## Signing in

- **An API key** (for your own account): in ServiceM8, **Settings** → **API Keys**. No developer account is needed.
- **Sign in with ServiceM8** (OAuth 2.0): register as a ServiceM8 development partner, add an add-on under
  **Developer**, with the callback address shown in the credential's form as its redirect address, and type its App ID
  and App Secret into the credential. It asks for `read_jobs`, `create_jobs`, `manage_jobs`, `read_job_materials`,
  `read_job_contacts`, `read_customers` and `publish_job_notes`.

## Actions

- **List jobs** (`list_jobs`): jobs not deleted, by status (`Quote`, `Work Order`, `Unsuccessful`, `Completed`),
  client, changed or completed since a time (the account's own time, `YYYY-MM-DD HH:MM:SS`), and a filter of your own
  in ServiceM8's words (`total_invoice_amount gt 500`).
- **Get a job** (`get_job`), **Create a job** (`create_job`, its new `uuid` given back) and **Update a job**
  (`update_job`; ServiceM8 asks for the status on every change).
- **List a job's materials** (`list_job_materials`): name, quantity, unit price without tax (`price`), the amount
  shown and the cost. Labour items are materials too. Numbers come as text (`"42.00"`): `Value()` makes them numbers.
- **List a job's contacts** (`list_job_contacts`): the job, billing and property manager contacts with phones and
  emails.
- **Get a client** (`get_client`): a client (a `company` in ServiceM8) with addresses and payment terms.
- **Add a note to a job** (`add_note`).

## Triggers

- **A job completed** (`job_completed`): ServiceM8 is asked every 5 minutes for jobs completed in the last three days
  (by its own date), and each new one starts a run with the job. ServiceM8's own webhooks are for partner add-ons and
  their deliveries are not signed, so the trigger asks instead.

## Not done

- Quotes as documents, invoices and payments, staff and scheduling (job activities), forms, assets, attachments, SMS
  and email through ServiceM8 (partner add-ons only).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up jobs - work orders over two pages, a job
read, a quote created (its uuid from the header), a job completed with what was done, its materials, contacts and
client, a note, a refusal in ServiceM8's words, and a poll finding a newly completed job.

```sh
openduct app check apps/servicem8 --bar 80
openduct app test apps/servicem8
```
