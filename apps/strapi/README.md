# Strapi

Content in a [Strapi](https://strapi.io) project: the documents of any of its content types listed, read, created,
changed and deleted, its single types, and the files of its Media Library.

Written by hand from Strapi's own documentation, read 2026-11-28: the REST API reference,
<https://docs.strapi.io/cms/api/rest>, its upload page, <https://docs.strapi.io/cms/api/rest/upload>, and its error
handling page, <https://docs.strapi.io/cms/error-handling>. The words here are our own. It is of **Strapi 5**, where a
document is reached by its `documentId` and its fields sit directly in the answer; a Strapi v4 answers in another
shape.

## Signing in

- **An API token** (`strapi`): made in the admin panel under **Settings > API Tokens**, with the rights the workflow
  needs (read-only, full access, or custom per content type); sent as `Authorization: Bearer`. The credential also
  holds your Strapi's address, such as `https://cms.example.com` - Strapi Cloud's or your own server's.

## Actions

A content type is named by its **plural API ID** (`articles`), a single type by its **API ID** (`homepage`), as the
Content-Type Builder shows them.

- **List documents** (`list_documents`): sorted, in one language, published or draft, if given; up to 1,000.
- **Get a document** (`get_document`), **Create a document** (`create_document`), **Change a document**
  (`update_document`), **Delete a document** (`delete_document`).
- **Get**, **Change** and **Delete a single type's document** (`get_single`, `update_single`, `delete_single`).
- **List media files** (`list_files`), **Get a media file** (`get_file`), **Delete a media file** (`delete_file`).

With Draft & Publish on, a document made or changed is published at once unless `status` is `draft`.

## Triggers

- **A new document** (`new_document`), asked every 5 minutes: each new document of a content type among its 100
  newest.
- **A document made or changed** (`document_changed`), asked every 5 minutes: each document made or changed, among
  the 100 changed last.

The first poll starts from now.

## Not done

- **Filters** (`filters[field][$eq]=value`) and field selection: the names of these query parameters hold the field,
  which an app's definition cannot yet make from an input. Sorting, `populate`, `locale` and `status` are offered.
- Uploading files (multipart) and changing a file's information; folders.
- The Users & Permissions plugin (users, roles, sign-in), GraphQL, and Strapi v4's answer shape.
- Strapi's own webhooks as a trigger (they are set up in the admin panel, not through this API).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference's requests and answers (`tests/`), with made-up values: every action, a
list over two pages, the trigger's polls for new and for changed documents, a refusal.

```sh
openduct app check apps/strapi --bar 80
openduct app test apps/strapi
```
