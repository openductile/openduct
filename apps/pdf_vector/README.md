# PDF Vector

Read documents with [PDF Vector](https://www.pdfvector.com): a PDF, Word, Excel or PowerPoint file, a picture or one
of 20 other kinds into Markdown or into fields, questions answered from it, and research papers searched.

## Signing in

- **An API key** (`pdf_vector`): from **API Keys** in your PDF Vector dashboard at <https://www.pdfvector.com>. It is
  sent as `Authorization: Bearer <key>`.

## Actions

Each kind of file has three: read it as text (`markdown`), ask a question about it, and take out fields in a shape
you give (a JSON Schema; the fields come back under `data`). A file is given by its web address (`url`) or in Base64.

- Any document: **Read a document as text** (`parse_document`), **Ask a question about a document**
  (`ask_document`), **Take fields out of a document** (`extract_document`).
- Invoices: `parse_invoice`, `ask_invoice`, `extract_invoice`.
- Passports, licences and IDs: `parse_identity`, `ask_identity`, `extract_identity`.
- Bank statements: `parse_bank_statement`, `ask_bank_statement`, `extract_bank_statement`.
- Research: **Search research papers** (`search_papers`), **Get papers by their ids** (`get_papers`), **Read a
  research paper as text** (`parse_paper`), **Find papers to cite for a text** (`find_citations`), **Get a paper's
  citations and references** (`get_paper_citations`), **Find similar papers** (`find_similar_papers`), **Search
  research grants** (`search_grants`).

Reading takes credits by the page and the model (`nano` to `max`); the searches take credits by the request, so a
search reads the one page asked for (`limit`, `offset`) and no more.

## Triggers

None: the API has no webhooks of its own (a request may name a `callback` address, which is not signed).

## Source

Facts (host, paths, fields, sign-in) from PDF Vector's own API description: the OpenAPI document its reference page
carries, <https://global.pdfvector.com/api/reference> ("API Reference" 0.20.6, read 2026-11-28; no licence stated,
so the labels and descriptions here are our own words). Written by hand.

## Not done

- Sending a file as an upload (multipart): a file is given by its address or in Base64.
- The `callback` of a request, and the `x-pdfvector-document-id` header (the same id goes in the body).
- The description gives no refusal's wording: it documents only that a 402 carries a code in `data.code`
  (`CREDITS_EXHAUSTED`, `BILLING_UNPAID_INVOICE` ...) beside a `message`. The step fails with the message when there
  is one, else with the code; the recorded refusal holds the code only.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description, with made-up values.

```sh
openduct app check apps/pdf_vector --bar 80
openduct app test apps/pdf_vector
```
