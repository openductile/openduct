# Contentful

Content in a [Contentful](https://www.contentful.com) space: entries and assets read, written, published and
archived, with the space's content types, languages and environments.

Written by hand from Contentful's own Content Management API reference,
<https://www.contentful.com/developers/docs/references/content-management-api/> (the overview and the pages of
entries, assets, content types, spaces, environments, locales, webhooks and search parameters), and its webhook
headers page, <https://www.contentful.com/developers/docs/extensibility/webhooks/headers>, read 2026-11-28. The pages
name no licence; the words here are our own.

## Signing in

- **A personal access token** (`contentful`): made under **Settings > CMA tokens** in the web app; sent as
  `Authorization: Bearer`. The credential also holds the space's id and the environment's (`master`, unless the
  space has others): every action works in that environment. A space kept in the EU gives the other address,
  `https://api.eu.contentful.com`.

## Actions

- **List entries** (`list_entries`): of one content type, matching a search, in an order, if given; up to 1,000.
- **Get an entry** (`get_entry`), **Create an entry** (`create_entry`: a draft, of the content type named).
- **Replace an entry** (`update_entry`: every field, at the version it has) and **Change an entry's fields**
  (`patch_entry`: only some, as JSON Patch steps).
- **Publish**, **Unpublish**, **Archive**, **Unarchive** and **Delete an entry** (`publish_entry`, `unpublish_entry`,
  `archive_entry`, `unarchive_entry`, `delete_entry`).
- **List assets** (`list_assets`), **Get an asset** (`get_asset`), **Create an asset** (`create_asset`: from a file at
  an address), **Process an asset's file** (`process_asset`), **Publish**, **Unpublish** and **Delete an asset**
  (`publish_asset`, `unpublish_asset`, `delete_asset`).
- **List content types** (`list_content_types`), **Get a content type** (`get_content_type`).
- **List languages** (`list_locales`), **List environments** (`list_environments`), **List spaces** (`list_spaces`).

Fields are given by language, as Contentful keeps them: `{title: {en-US: Hello}}`. A change names the version the
entry has (`sys.version`), so a change someone else made meanwhile is not written over; Contentful refuses one that
is out of date.

## Triggers

- **Content published or changed** (`content_changed`): each entry or asset published - or made, saved, unpublished,
  archived or deleted, as the topics say - in one environment if named. Turning the workflow on makes a webhook in
  the space (`POST /spaces/{space}/webhook_definitions`) with a secret header of its own, which Contentful sends with
  every delivery and does not show again; a delivery without it is refused. Turning the workflow off removes the
  webhook.

## Not done

- Contentful's own request verification (its signed deliveries) is not checked; the trigger checks a secret header
  instead - a documented feature of webhook definitions.
- Files uploaded from a run (the upload API, another host), content types and locales made or changed, tags, tasks,
  comments, releases, scheduled and bulk actions, roles and members.
- The Content Delivery and Preview APIs (other hosts and tokens): the Management API reads the same entries.
- Cursor pages: the lists walk by `skip`, 100 at a time, up to 1,000.
- The reference's pages do not show an error's body; a refusal is told in its `message`.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference's requests and examples (`tests/`), with made-up values: every action,
entries over two pages, the EU address, the webhook made and removed, deliveries with and without the secret header, a
refusal.

```sh
openduct app check apps/contentful --bar 80
openduct app test apps/contentful
```
