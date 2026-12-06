# Pinterest

Pins on [Pinterest](https://www.pinterest.com): made on a board from a picture's public address, listed and read,
with the account's boards to choose from and its best pins by saves, clicks and views.

## Source

Written by hand from Pinterest's REST API v5 description, <https://github.com/pinterest/api-description>
(`v5/openapi.yaml`, version 5.32.0, shown at <https://developers.pinterest.com/docs/api/v5/>), and its
[authentication guide](https://developers.pinterest.com/docs/getting-started/set-up-authentication-and-authorization/),
both read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

**Sign in with Pinterest** (`pinterest`). Once, the installation's admin makes an app in
[Pinterest's developer pages](https://developers.pinterest.com/apps/), adds OpenDuct's callback address
(`https://<your studio>/oauth/callback`) as its redirect URI, and enters the app's id and secret under
**Settings → App sign-ins → Pinterest**. Scopes: `boards:read`, `boards:write`, `pins:read`, `pins:write` and
`user_accounts:read`. Pinterest takes the app's id and secret as HTTP basic when it gives and renews a token.

Pinterest reviews each app: a new app has **Trial access**, and the pins and boards it makes are seen only by their
maker. Ask Pinterest for **Standard access** (from the app's page, with a short video of the app in use) before pins
should be seen by everyone. Apps registered from 14 September 2026 may be refused other people's boards and pins
(`PINNER_DATA_ACCESS_DENIED`) unless Pinterest allows it: sign in with the account whose boards these are.

## Actions

- **List my boards** (`list_boards`): each board's id (what a pin is made on), name, description, privacy, number of
  pins and followers; every page.
- **Make a pin** (`create_pin`, the default): on a board (or a section of it), from a picture's public address, with a
  title (up to 100 characters), description (up to 800), the page it opens, and alt text. Longer text is cut.
- **Get a pin** (`get_pin`) and **List a board's pins** (`list_board_pins`, every page).
- **My best pins over a period** (`top_pins`): up to 50 pins between two days in the last 90, best by engagement,
  saves, views, pin clicks or outbound clicks, each with its `saves`, `impressions`, `pin_clicks`, `outbound_clicks`,
  `engagement` and a `link` to it. Pinterest gives this for business accounts.

## Triggers

- **A new pin on a board** (`new_pin`): each new pin on the board given, asked every 15 minutes, with its title,
  description, link and when it was made. The first look only notes the pins already there. Tested with recorded
  exchanges only (added 2026-12-04).

## Not done

- Video pins and pins of several pictures, board sections, changing and deleting pins and boards, ads, catalogs,
  and one pin's own analytics by day.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - boards over two pages, a pin made
for a product, one read, a board's pins, last month's best pins by saves, and a refusal in Pinterest's words.

```sh
openduct app check apps/pinterest --bar 80
openduct app test apps/pinterest
```
