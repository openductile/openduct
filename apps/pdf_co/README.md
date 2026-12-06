# PDF.co

Read, make and change PDFs with [PDF.co](https://pdf.co): a PDF's text and tables, PDFs from HTML, web pages,
documents and pictures, merging and splitting, filling forms, reading invoices and barcodes.

## Signing in

- **An API key** (`pdf_co`): in your PDF.co account page, <https://app.pdf.co/account>. It is sent as the `x-api-key`
  header.

## How a file is given, and what comes back

Every action takes a file by its **web address** (`url`): one of your own, or a PDF.co address from **Keep a file at
PDF.co for an hour** (`upload_from_url`). The answer holds the address of the file made (`url`, or `urls` for
several), which lasts an hour unless `expiration` says otherwise; the reading actions give the result itself (`body`)
with `inline`.

A big file is run in the background with `async`: the answer is a `jobId`, and a workflow waits (a `wait` step), then
**Get a job** (`get_job`) until its `status` is `success`. **Read an invoice** always runs so.

## Actions

- Reading: **Read a PDF's text** (`pdf_to_text`), **Read a PDF's tables as CSV** (`pdf_to_csv`), **Read a PDF as
  JSON** (`pdf_to_json`), **Turn a PDF into a spreadsheet** (`pdf_to_xlsx`), **Turn a PDF's pages into pictures**
  (`pdf_to_png`), **Find text in a PDF** (`find_text`), **Get a PDF's details** (`get_pdf_info`), **Read barcodes**
  (`read_barcodes`).
- Reading into fields: **Read an invoice** (`parse_invoice`), **Read a document with a template** (`parse_document`),
  **List parser templates** (`list_parser_templates`).
- Making: **Make a PDF from HTML** (`pdf_from_html`), **Make a PDF from a web page** (`pdf_from_url`), **Make a PDF
  from a document** (`pdf_from_document`), **Make a PDF from pictures** (`pdf_from_images`).
- Changing: **Merge PDFs** (`merge_pdfs`), **Merge documents of any kind into a PDF** (`merge_documents`), **Split a
  PDF** (`split_pdf`), **Replace text in a PDF** (`replace_text`), **Fill or write on a PDF** (`fill_pdf`), **Make a
  scanned PDF searchable** (`make_searchable`), **Make a PDF smaller** (`compress_pdf`).
- **Keep a file at PDF.co for an hour** (`upload_from_url`), **Get a job** (`get_job`), **Get the credits left**
  (`get_balance`).

## Triggers

None. PDF.co can call an address when a background job ends (`callback`), but it does not sign the call, so a
workflow asks with **Get a job** instead.

## Source

Facts (host, paths, fields, sign-in, refusals) from PDF.co's own API description,
<https://docs.pdf.co/openapi.json> (OpenAPI 3.0.1, "PDF.co API 1.0", fetched 2026-11-28; no licence stated, so the
labels and descriptions here are our own words), and its reference pages at <https://developer.pdf.co/api>
(response codes, job check, account balance, split, find, info, barcode reader, AI Invoice Parser; read 2026-11-28).
Written by hand after `openduct app from-openapi` showed the operations.

## Not done

- Sending a file itself (`/v1/file/upload`, a multipart upload, and the pre-signed address, a raw body): files are
  given by address.
- The other conversions (XML, HTML, JPG, WEBP, TIFF, PDF/A, e-invoices, from CSV and e-mail files, Excel to other
  formats), deleting and rotating pages, passwords, the classifier, making barcodes, sending e-mail.
- The `callback` address of a background job (unsigned).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description and the reference pages' examples, with made-up values; the
two refusals are PDF.co's documented answers.co account.

```sh
openduct app check apps/pdf_co --bar 80
openduct app test apps/pdf_co
```
