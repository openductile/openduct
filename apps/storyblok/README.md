# Storyblok

Content in a [Storyblok](https://www.storyblok.com) space: stories listed, read, written and published, with the
space's blocks, assets and datasources.

Written by hand from Storyblok's own documentation, read 2026-11-28: the Management API reference,
<https://www.storyblok.com/docs/api/management> (its overview and the pages of stories, components, assets, spaces,
datasources, datasource entries and webhooks), the webhooks concept page,
<https://www.storyblok.com/docs/concepts/webhooks>, and the signature tutorial it links,
<https://www.storyblok.com/tp/webhook-secret-with-different-technologies>. Storyblok publishes no API description
(its OpenAPI files are private); the pages name no licence, and the words here are our own.

## Signing in

- **A personal access token** (`storyblok`): made under **My account > Account settings > Personal access tokens**;
  sent as the `Authorization` header, as it is. The credential also holds the space's id, a number: every action
  works in that space. A space outside the EU gives its region's address: `https://api-us.storyblok.com/v1`,
  `https://api-ca.storyblok.com/v1`, `https://api-ap.storyblok.com/v1` or `https://app.storyblokchina.cn/v1`.

## Actions

- **List stories** (`list_stories`): without their content - by a search, a slug's start, tags, blocks, published or
  not; up to 1,000.
- **Get a story** (`get_story`), **Create a story** (`create_story`), **Change a story** (`update_story`), **Delete a
  story** (`delete_story`), **Publish a story** (`publish_story`), **Unpublish a story** (`unpublish_story`).
- **List blocks** (`list_components`), **Get a block** (`get_component`).
- **List assets** (`list_assets`), **Get an asset** (`get_asset`), **Delete an asset** (`delete_asset`).
- **Get the space** (`get_space`), **List spaces** (`list_spaces`).
- **List datasources** (`list_datasources`), **List a datasource's entries** (`list_datasource_entries`), **Add a
  datasource entry** (`create_datasource_entry`).

A story's content is a record with `component` (the content type's name) and its fields, as Storyblok keeps it.

## Triggers

- **A story published or changed** (`story_event`): each story published - or unpublished, deleted or moved, as
  chosen. Turning the workflow on makes a webhook in the space (`POST /spaces/{space}/webhook_endpoints`, which needs
  an admin's or owner's token) with a secret made for it; Storyblok signs each delivery with HMAC-SHA1 of the body
  under that secret, in the header `webhook-signature`, and a delivery not so signed is refused. Turning the workflow
  off removes the webhook. A delivery names the story (`story_id`, `full_slug`, `action`): read it in full with **Get
  a story**. Storyblok offers webhook secrets on its paid plans only.

## Not done

- Filter queries (`filter_query[field][operation]=...`): the names of these query parameters hold the field, which an
  app's definition cannot yet make from an input.
- Uploading assets (a signed upload in several steps), folders, tags, releases, workflows, collaborators, blocks made
  or changed, story versions, import and export.
- The Content Delivery API (another host and token), and signing in with OAuth (for Storyblok's own apps).
- The reference does not show what publishing answers, nor an error's body: Publish and Unpublish name no output,
  and a refusal is told by its status. Get an asset gives the answer as it comes.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference's requests and objects (`tests/`), with made-up values: every action,
stories over two pages by the `total` header, another region's address, the webhook made and removed, a delivery signed
as the tutorial shows and a forged one, a refusal.

```sh
openduct app check apps/storyblok --bar 80
openduct app test apps/storyblok
```
