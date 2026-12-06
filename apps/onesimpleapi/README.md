# One Simple API

Small jobs done by [One Simple API](https://onesimpleapi.com): an e-mail address checked before it joins a list, a
web page turned into a PDF or a picture, a link shortened or followed, a QR code made, money converted.

Written by hand from OneSimpleApi's documentation: <https://onesimpleapi.com/docs> and the pages under it for each
API (fetched 2026-11-28; the documentation carries no open licence, so labels and descriptions are our own words).

## Signing in

- **An access token** (`onesimpleapi`): made in One Simple API under Tokens, with the features you use turned on
  for it. It goes in the `token` parameter of each request, as the documentation shows.

## Actions

- **Check an e-mail address** (`validate_email`, the default): well formed, a domain that takes mail, free,
  throwaway, shared - and a deliverability of GOOD, FAIR, CATCH-ALL or BAD.
- **Follow a short link** (`expand_url`), **Shorten a link** (`shorten_url`).
- **Look up a web page's title and preview** (`get_page_info`), **Check a web page and its certificate**
  (`get_page_status`).
- **Take a picture of a web page** (`take_screenshot`), **Turn a web page into a PDF** (`page_to_pdf`): each gives
  the address of the file made.
- **Make a QR code** (`create_qr_code`).
- **Convert money** (`convert_currency`).
- **Measure how a text reads** (`get_readability`), **Look up a photo's details** (`get_image_info`), **Pick a
  colour for a text** (`get_color`).

## Not done

- The many options of screenshots, PDFs and QR codes (clicks and waits, cookies, videos, page ranges, logos and
  frames), pictures resized and delivered, PDF signing, and the purchasing-power discount.
- Screenshots and PDFs from HTML of your own (a POST with a JSON body).
- Listing and deleting short links: the documentation gives their addresses but not what they answer.
- The JSON answers of Convert money and Turn a web page into a PDF: the documentation shows no example of them, so
  both are asked for as text - the converted value, and the PDF's address.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the documentation's requests and answers (`tests/`), with a made-up token and reserved
domains. The documentation says nothing of what a refusal holds, so the recorded refusal is a bare 401 and its words are
OpenDuct's own.

```sh
openduct app check apps/onesimpleapi
openduct app test apps/onesimpleapi
```
