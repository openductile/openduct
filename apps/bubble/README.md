# Bubble

Things in the database of your own [Bubble](https://bubble.io) app, through the app's Data API: searched with
constraints, read, added (one or up to 1,000 at once), changed, replaced and removed; and a workflow started for each
thing added or changed.

Written by hand from Bubble's own manual, <https://manual.bubble.io> (the reference pages *Data API requests* and
*Data API endpoints*, and the guides *Data API requests* and *How to authenticate*; read 2026-11-28). Bubble publishes
it under no open licence: only the API's facts are used here, in our own words.

## Signing in

Each Bubble app has its own address, so the address comes from the credential. Two kinds:

- **An API token (a live app on bubbleapps.io)**: the app's name (`shop` for `shop.bubbleapps.io`) and an API token.
- **An API token (your own domain, or a development version)**: the Data API's root address as the app's
  **Settings - API** shows it, without `/obj` - `https://yourdomain.com/api/1.1`, or
  `https://shop.bubbleapps.io/version-test/api/1.1` for the development version - and an API token.

The token is an admin API key made in the Bubble editor; it is sent as `Authorization: Bearer ...`. In the app, the
Data API must be turned on for each data type it should reach, and - for the live app - the settings deployed.
A token of one of the app's Users works too, within what the data types' privacy rules allow (*Find this in
searches*, *Create via API*, *Modify via API*, *Delete via API*).

## Actions

- **Search for things** (`list_things`): every page; constraints as Bubble writes them (JSON text), in the order of a
  field.
- **Look up a thing** (`get_thing`), **Add a thing** (`create_thing`, the default), **Change a thing**
  (`update_thing`: only the fields given), **Replace a thing** (`replace_thing`: every field), **Delete a thing**
  (`delete_thing`).
- **Add many things** (`create_things`): up to 1,000, one JSON record on each line; Bubble answers a line for each.

A data type and its fields are named as the Data API names them: the type in lowercase without spaces (`rentalunit`),
a field as a look-up shows it (`Unit name`). A search lists at most 50,000 things (Bubble's limit below Enterprise).

## Triggers

- **A new thing** (`new_thing`), asked every 5 minutes: each thing of a data type added, newest first.
- **A thing added or changed** (`changed_thing`), asked every 5 minutes: each thing whose Modified Date is new.

## Not done

- The Workflow API (starting the app's backend workflows) and signing a User in to get a token.
- More than one field to sort by (`additional_sort_fields`).
- Webhooks: a Bubble app sends what its own workflows are built to send, so there is none to describe.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Bubble's manual (`tests/`): what each request sends, answers of the documented shapes (two
pages by cursor, an app's own domain, the plain-text bulk call), refusals in Bubble's own words (a thing that is not
there, a field it does not know, a privacy rule), and both polls.

```sh
openduct app check apps/bubble --bar 80
openduct app test apps/bubble
```
