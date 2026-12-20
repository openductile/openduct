# OCR.space

Text read from pictures and scanned PDFs - a receipt photo, a scanned invoice, a letter, a form - by
[OCR.space](https://ocr.space), a service that does only that. No AI step is used: the file goes to OCR.space and
nowhere else, and the text comes back.

Written by hand from OCR.space's API page, <https://ocr.space/OCRAPI>, and its FAQ, <https://ocr.space/faq> (both
read 2026-12-13).

## What is sent where

- **The whole file goes to OCR.space**, a service of a9t9 software GmbH: with a free key to `api.ocr.space`; with a
  PRO or PRO PDF key to the PRO server the credential names. With **Read the text of a picture or PDF at an
  address**, only the address is sent, and OCR.space fetches the file itself.
- **The API key** goes with each request, in the `apikey` header.
- OCR.space's FAQ says it keeps no documents or pictures on its servers. Before receipts, invoices or ID documents
  are sent, it is worth reading its privacy policy, linked from its pages.

## Signing in

Each kind of key is a kind of credential, since each plan takes files of another size and the PRO plans have
servers of their own:

- **A free API key** (`ocr_space`): registered for at <https://ocr.space/ocrapi>, sent by e-mail.
- **A PRO API key** (`ocr_space_pro`) and **A PRO PDF API key** (`ocr_space_pro_pdf`): from the welcome e-mail,
  which also gives the plan's two server addresses. The credential takes one of them - `apipro1.ocr.space`, or the
  whole address as written, `https://apipro1.ocr.space/parse/image`; only the server's name is used. It must be on
  `ocr.space`.

A PRO key does not work on the free address, nor a free key on a PRO server.

## Actions

- **Read the text of a picture or PDF** (`read_file`, the default): a run's file - from a form's upload, an e-mail's
  attachment, a messenger's photo, a storage app - sent as a form's file part.
- **Read the text of a picture or PDF at an address** (`read_url`): OCR.space fetches it. The address must give the
  file with its own type (`image/png`, `application/pdf`), or `file_type` must say it.

Both take:

| Input | What it does | OCR.space's name |
|---|---|---|
| `language` | The language, as a three-letter code: `eng`, `ger`, `fre`, `spa`, `chs`... Empty: engines 2 and 3 tell it themselves, which OCR.space recommends | `language` |
| `engine` | 1, 2 or 3. 2 when empty. 3 reads handwriting, tables and stylised letters best, more slowly, and has its own, smaller monthly allowance; 1 is retired and runs as 2 | `OCREngine` |
| `auto_rotate` | Turn the picture the right way up first; each page then says by how much (`orientation`) | `detectOrientation` |
| `table` | Keep the text line by line - for receipts, invoices and tables | `isTable` |
| `scale` | Enlarge it first, which can help a low-resolution scan | `scale` |
| `word_positions` | Also say where each word is on the page | `isOverlayRequired` |
| `file_type` | `PDF`, `PNG`, `JPG`, `GIF`, `TIF` or `BMP`, when the file's own type is wrong (a messenger's `application/octet-stream`) | `filetype` |

Each gives:

- `text`: every page's text, one after another.
- `pages`: one for a picture, one for each page of a PDF (or of a multi-page TIFF), in order - each with its `text`,
  the `error` OCR.space gave for a page it could not read, its `orientation` (0, 90, 180 or 270, when `auto_rotate`
  asked), and with `word_positions` its `lines`: each line's `text`, `top` and `height`, and its `words`, each with
  its `text`, `left`, `top`, `width` and `height` in pixels.
- `all_read`: false when only some pages could be read (the others have their `error`).
- `milliseconds`: how long OCR.space took.

A file OCR.space could not read at all - every page failed, or the file could not be opened or fetched - fails the
step in OCR.space's own words.

## Limits

OCR.space's API page gives each plan's limits:

| Plan | A file at most | A PDF's pages at most | Requests a month |
|---|---|---|---|
| Free | 1 MB | 3 | 25,000 (and 500 a day from one address) |
| PRO | 5 MB | 3 | 300,000 |
| PRO PDF | 100 MB or more | 999 or more | 300,000 |

- **A file larger than the plan takes is refused before it is sent**, saying its size and the plan's limit: more
  than 1 MB (1,048,576 bytes) with a free key, more than 5 MB with a PRO key. A run's file is at most 10 MB in any
  case, so with a PRO PDF key a larger PDF is better given by its address.
- **The page limits are not checked before sending**: a PDF's pages are not counted here. OCR.space's page does not
  say what it does with a longer PDF.
- Engine 3 has its own allowance: 1,000 a month on the free plan, 30,000 on the PRO plans.
- A request may take two minutes before the step gives up; engine 3 takes longer on large files.

## Not done

- **A PDF's page range**: OCR.space's API page documents none.
- **A searchable PDF** (`isCreateSearchablePdf`), and sending a file as Base64 text (`base64Image`): a run's file is
  sent as a file.
- **The GET address** (`/parse/imageurl`), which puts the key in the address.

## Tested

Not run against a live account; tested against recorded exchanges.

The answers are in the shape OCR.space's API page shows - the words' positions are its own illustration's - with
the texts and error words made up. Not proven against the service: whether its error words come as text (as its
page says) or as a list of texts (both are read); where in the answer `TextOrientation` comes (its page does not say;
it is read from each page); and the PRO servers' addresses, which only the welcome e-mail gives. The recorded tests
cannot check a file's bytes: a test run sends none.

```sh
openduct app check apps/ocr_space
openduct app test apps/ocr_space
```
