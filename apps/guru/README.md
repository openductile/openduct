# Guru

Knowledge cards in [Guru](https://www.getguru.com): cards searched, read, added and changed, and folders and
collections listed.

## Source

Written by hand from Guru's developer documentation, read on 2026-12-19: the API's Overview at
<https://developer.getguru.com/reference/authentication>, Pagination at
<https://developer.getguru.com/docs/paging>, Listing Cards at <https://developer.getguru.com/docs/listing-cards>,
and the reference pages of Search for cards, Get card, Create card, Update card, List collections, List folders
and Get folder (each with its OpenAPI definition). Labels and descriptions are our own words.

## Signing in

Guru's API takes HTTP basic authentication. In Guru, under Settings, API Access, make a token:

- a **user token** reads and writes as that user: give the user's **email address** and the token;
- a **collection token** only reads, and only one collection: give the **collection's id** in place of the email
  address.

## Actions

Lists follow Guru's `Link` header (`rel="next-page"`) until there is none.

- **Search cards** (`search_cards`): by words (`query`), by a filter in Guru Query Language (`filter`), or both;
  50 a page, up to 250.
- **Look up a card** (`get_card`).
- **Add a card** (`create_card`): `title` and `content` are required. It is shared with the team unless
  `share_status` says `PRIVATE` or `PUBLIC`.
- **Change a card** (`update_card`): Guru writes the card again from what is sent. `title`, `content` and
  `share_status` are required each time, and tags not given again are removed.
- **List folders** (`list_folders`) and **Look up a folder** (`get_folder`): what Guru once called boards.
- **List collections** (`list_collections`). What Check asks.

## Limits

- The reference shows no body for a refusal, so a refused step says the status and whatever words the answer
  holds.
- Verifying a card, comments, tags, a folder's cards, groups, people, analytics, answers and webhooks are not
  done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (a search over two pages by the Link header) and a refusal (401,
with no body, as the reference describes none), with made-up data shaped as the reference's schemas.

```sh
openduct app check apps/guru --bar 80
openduct app test apps/guru
```
