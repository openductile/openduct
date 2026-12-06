# Documenso

[Documenso](https://documenso.com), the open-source document signing platform, on Documenso's cloud or your own
server: documents found and read, the signed PDF downloaded, documents sent for signing or sent again, and a run for
each document signed, completed or rejected.

## Source

Written by hand from Documenso's v2 API (its OpenAPI description, <https://app.documenso.com/api/v2/openapi.json>)
and developer documentation (<https://docs.documenso.com/developers/api>, with the webhook setup, events and
verification pages), read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

- **API token**: in Documenso, your team's settings → **API Tokens** → **Create Token** (it starts `api_`). A token
  belongs to one team and reaches that team's documents. It is sent in the `Authorization` header as it is.
- **Your own Documenso** (optional): its API address, such as `https://sign.example.com/api/v2`; Documenso's cloud
  when empty.
- **Webhook secret** (only for the trigger): the secret entered on the webhook in Documenso.

## Actions

- **Find documents** (`list_envelopes`): matching a search, of a status (`DRAFT`, `PENDING`, `COMPLETED`,
  `REJECTED`, `CANCELLED`), newest first; documents by default, or templates. Up to 1,000.
- **Get a document** (`get_envelope`): with its `recipients` and its files (`envelopeItems`, each with the `id` its
  PDF is downloaded by).
- **Download a document's PDF** (`download_item`): `signed` (by default), `original` or `pending`; kept as a file of
  the run.
- **Send a document for signing** (`send_for_signing`): a draft to its recipients, with a subject and message; gives
  each recipient's signing link.
- **Send a document again** (`send_again`): to recipients who have not signed, renewing their links.

## Triggers

- **A document signed, completed or rejected** (`document_event`): each event a Documenso webhook sends, by default
  only `DOCUMENT_COMPLETED` (others when named: `DOCUMENT_SIGNED`, `DOCUMENT_REJECTED`, `DOCUMENT_SENT`,
  `DOCUMENT_OPENED`, `DOCUMENT_CANCELLED`...): `event`, `createdAt` and `payload` (`envelopeId`, `title`, `status`,
  `completedAt`, `recipients`). In Documenso, your team's settings → **Webhooks** → **Create Webhook**: this
  trigger's address, the events, and a long random **Secret**, the same as the credential's webhook secret.
  Documenso sends the secret in its `X-Documenso-Secret` header; a delivery without it runs nothing.

## Not done

- Creating documents and templates, recipients and fields, folders, and the v1 API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with a made-up lease - the completed documents, one
read on a Documenso of one's own, its signed PDF, a draft sent and sent again, a document not found, a completed
document with the secret, and one with another secret.

```sh
openduct app check apps/documenso --bar 80
openduct app test apps/documenso
```
