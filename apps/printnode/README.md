# PrintNode

Printing from the cloud with [PrintNode](https://www.printnode.com): the PrintNode client runs on a computer next to
the printers, and a workflow sends it PDFs or raw printer data (shipping labels, receipts) to print. Printers are
listed, a document printed - once per key, when one is given - and print jobs and their states read.

## Source

Written by hand from PrintNode's API reference, <https://www.printnode.com/en/docs/api/curl>, read on 2026-12-04:
authentication (the API key as the HTTP basic user name, no password), the child account headers, computers,
printers, print jobs (`POST /printjobs`, its content types and options, the `X-Idempotency-Key` header), print job
states, paging and the `{code, message, uid}` refusals. Labels and descriptions are our own words.

## Signing in

**An API key**: in PrintNode's web app, **API** → **API Keys** → create one. An integrator account acting for one of
its child accounts gives that account's id too.

## Actions

- **List computers** (`list_computers`): the computers running the PrintNode client, connected or not.
- **List printers** (`list_printers`): all, one computer's, or those whose ids are given; with state and capabilities.
- **Print a document** (`print`): a PDF by its address (`pdf_uri`, the default) or as Base64 (`pdf_base64`), or raw
  printer data (`raw_uri`, `raw_base64`: ZPL, ESC/POS...); title, source, copies and other options (`paper`,
  `duplex`, `bin`, `fit_to_page`, `pages`...). Given a `key` - such as the order's id - the same key again within 24
  hours prints nothing: PrintNode refuses it with 409. Gives the print job's id.
- **List print jobs** (`list_print_jobs`): newest first; all, one printer's, or those whose ids are given.
- **Follow a print job** (`get_print_job_states`): `new`, `sent_to_client`, `done` (handed to the print queue),
  `error` or `expired`, with a message.

## Not done

- PrintNode's webhooks: its reference does not say how a webhook's secret is sent, and a target must answer with an
  `X-PrintNode-Webhook-Status` header, which a workflow's address does not send. Follow a job's state instead.
- Scales, child account management and downloads of the client.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - computers, printers, a packing
slip printed with a key for a child account, print jobs, a job's states, and a refusal in PrintNode's words.

```sh
openduct app check apps/printnode --bar 80
openduct app test apps/printnode
```
