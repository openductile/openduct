# HTML/CSS to Image

Images made with [HTML/CSS to Image](https://htmlcsstoimage.com) from your own HTML and CSS, or from a page's address:
social cards, certificates, receipts and banners, as PNG, JPG, WebP or PDF, each kept at an address of its own.

## Source

Written by hand from HTML/CSS to Image's API documentation,
<https://docs.htmlcsstoimage.com/getting-started/using-the-api/>, read on 2026-12-04: HTTP basic sign-in with the User
ID and API key; `POST /v1/image` and its parameters; `GET /v1/images` (`count` up to 50, `page_token`); `DELETE
/v1/image/{id}`; and the `{error, statusCode, message}` refusals. Labels and descriptions are our own words.

## Signing in

**Your User ID and API key**: in the HTML/CSS to Image dashboard, **API Keys**. They are sent as the user name and
password of HTTP basic sign-in. A key can be limited to some permissions: making images needs `images:create`,
listing them `images:read`, deleting them `images:delete`.

## Actions

- **Make an image** (`create_image`): from `html` and `css` - or from a public page's `url` instead - with Google fonts
  (`Inter|Roboto`), a CSS `selector` to crop to one part, the `format` (`png`, `jpg`, `webp`, `pdf`), the page's width
  and height (both together), the pixel ratio, a wait before the picture, a transparent background, the whole page's
  height, light or dark, a time zone, and `dedupe_duration_s` to get the same image back without a credit when it was
  made a moment ago. Gives the image's `url` and `id`. Each image made uses one credit of the plan.
- **List images** (`list_images`): each image's `id`, `url` and `created_at`, every page up to 500.
- **Delete an image** (`delete_image`): by its id.

## Not done

- Templates kept at HTML/CSS to Image and images made from them: the documentation shows no answer for that call.
- Making many images in one call (a paid feature) and PDF page options.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a listing card from HTML and CSS
with a Google font, a whole page at an address as JPG, the images over two pages, one deleted, and a refusal for a call
with neither HTML nor an address.

```sh
openduct app check apps/html_css_to_image --bar 80
openduct app test apps/html_css_to_image
```
