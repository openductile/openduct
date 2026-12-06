# Cloudinary

Images, videos and files in Cloudinary: uploaded from an address, read, listed, searched and removed; and the
addresses Cloudinary tells when an upload (or another event) finishes.

## Source

Written by hand from Cloudinary's documentation (<https://cloudinary.com/documentation>, read 2026-12-04): the
Upload API overview (Basic Authentication, regional hosts, errors) and its upload and destroy reference; the Admin
API overview and its Get resources, Get details of a single resource, Search for resources and Triggers reference;
Notifications and Verifying notification signatures. Labels are our own words.

## Signing in

- **Cloud name**, **API key** and **API secret**: Cloudinary Console, **Settings > API Keys**. Sent as Basic
  Authentication, which both the Upload and Admin APIs take - no signatures to work out.
- **Region**: `eu` (`api-eu.cloudinary.com`) or `ap` (`api-ap.cloudinary.com`) when the account is kept there;
  empty for the others.

Cloudinary's documentation signs these APIs in with the key and secret only.

## Actions

- **Upload from an address** (`upload`, the default): Cloudinary fetches the file from an address (or takes a data
  URI) - `resource_type` `auto` unless you say - with its `public_id`, `asset_folder` and `tags`. Gives the
  `public_id`, `format`, `width`, `height`, `bytes` and `secure_url`. A file of the run itself is sent with an
  **HTTP** step's `multipart` to the same address.
- **Read a file's details** (`get_asset`), **List files** (`list_assets`: newest first, every page; by `prefix` or
  since `start_at`), **Search files** (`search`: Cloudinary's own search words, newest first, every page).
- **Remove a file** (`destroy`): gives `ok`, or `not found`.
- **List notification addresses**, **Add a notification address**, **Remove a notification address**
  (`list_triggers`, `add_trigger`, `delete_trigger`): the addresses Cloudinary tells of an event - `upload` for each
  finished upload, `delete`, `rename` and more - for the whole product environment.

A delivery address with a transformation is the file's own address with the transformation after `/upload/`:
`https://res.cloudinary.com/<cloud name>/image/upload/w_800,q_auto/<public id>` - a formula makes it.

## Triggers

None in this app. Cloudinary signs a notification with a SHA-1 (or SHA-256) hash of its body, its time and the API
secret run together (`X-Cld-Signature`), which an app trigger cannot check. Give **Add a notification address** a workflow's
webhook address with a token of its own (`?token=...`), and read the file back with **Read a file's details**
before trusting what the notification says.

## Not done

- Transformations kept on upload (eager), explicit, renaming, tags and metadata changes, folders, archives, upload
  presets and add-ons.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a photo uploaded from an address,
read (EU account, a public id with a folder path), listed over two pages, searched and removed, and notification
addresses listed, added and removed, and a public id that is not there refused.

```sh
openduct app check apps/cloudinary --bar 80
openduct app test apps/cloudinary
```
