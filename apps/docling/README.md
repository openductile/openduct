# Docling

Your own [Docling](https://github.com/docling-project/docling) server (docling-serve) turns PDFs, Word, PowerPoint,
Excel, web pages and scanned pages (with OCR) into clean Markdown or plain text, tables and headings kept - ready to
split and index for answers from your documents. Documents go to your server only.

## Source

Written by hand from docling-serve's own documentation (<https://github.com/docling-project/docling-serve>,
`docs/usage.md` and `docs/configuration.md`, read 2026-12-04). Labels and descriptions are our own words.

## Signing in

Enter the server's address (docling-serve listens on port 5001 by default). When the server is started with
`DOCLING_SERVE_API_KEY`, choose **Docling's address and its API key** and enter that key; it goes in the `X-Api-Key`
header.

## Actions

- **Convert a document at a web address** (`convert_url`) and **Convert a file** (`convert_file`, the file's Base64
  text - from an **Extract from a file** step with `format: base64` - and its name with its extension): the document
  as `markdown` and `text`, with `status` (`success`, `partial_success`), what went wrong on some pages in `errors`,
  and `seconds`. Optional: `ocr_languages` (such as `en`, `de`), `force_ocr` for scans whose text layer is poor, and
  `tables` (`accurate` or `fast`). Each waits up to five minutes.
- **Start converting a long document** (`start_conversion`), **Check a conversion** (`check_conversion`) and **Get a
  conversion's result** (`get_result`): the same, for a document that takes longer - a task id at once, its status
  (`pending`, `started`, `success`, `failure`), then the Markdown.

A document Docling could not convert at all comes back as a refusal with Docling's reason.

## Triggers

None.

## Not done

- Files sent as a form upload (the Base64 route does the same), chunking on the server, images and page images, the
  JSON and DocTags outputs, the vision-model pipelines and picture descriptions, and zip answers for several
  documents.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a PDF by its address, a scan sent
as Base64 with OCR languages and the API key (converted in part), a long document started, checked and its result read,
a document that could not be converted, and a wrong API key.

```sh
openduct app check apps/docling --bar 80
openduct app test apps/docling
```
