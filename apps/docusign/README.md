# DocuSign

Envelopes sent for signature in [DocuSign](https://www.docusign.com): their status, signers, the fields signers filled
in and the signed documents - and Connect's events, as each envelope is sent, signed, declined or voided.

## Source

Written by hand from DocuSign's eSignature REST API v2.1 reference and platform pages,
<https://developers.docusign.com>, read on 2026-12-04: Authorization Code Grant, User Info, Envelopes (get, list
status changes), EnvelopeRecipients, EnvelopeDocuments (list, get), EnvelopeFormData, Connect's JSON SIM event model,
its event triggers and HMAC validation. Labels and descriptions are our own words.

## Signing in

- **Sign in with DocuSign** (`docusign`), or **a developer account** (`docusign_developer`, account-d.docusign.com).
  Whoever adds the credential makes an app (an integration key) in DocuSign's **Apps and Keys** page, with a secret
  key and the callback address shown in the credential's form as its redirect URI, and types them into the credential.
  Scopes: `signature` and `extended` (so the sign-in keeps renewing). Once signed in, the account's id and address
  are read from the sign-in's user info (its default account). DocuSign reviews an integration key before it may be
  used with production accounts (its "go-live"): try it on a developer account first.
- **Connect's HMAC key** (`docusign_connect`), for the trigger only: an admin makes a key under **Settings → Connect →
  Connect Keys** and puts it in a credential of this kind.

## Actions

- **Look up an envelope** (`get_envelope`): its status, subject, sender and times, with its signers and documents.
- **List envelopes** (`list_envelopes`): those changed since a time, of some statuses or with words in the subject;
  up to 1,000.
- **List an envelope's recipients** (`list_recipients`): each one's name, email, status and when they signed.
- **Get the fields filled in on an envelope** (`get_form_data`): what each signer wrote in the documents' fields, by
  the fields' names. Needs the account's sending setting "Allow sender to download form data".
- **List an envelope's documents** (`list_documents`), and **Download a document** (`download_document`): one document
  as a PDF, or all of them as one PDF (`combined`) with the certificate of completion when asked, kept by the run as
  a file.

## Triggers

- **An envelope event** (`envelope_event`): each event Connect sends - `envelope-sent`, `envelope-delivered`,
  `envelope-completed`, `envelope-declined`, `envelope-voided` and the others DocuSign lists - for the events the
  workflow names. In **Settings → Connect**, add a custom configuration with the workflow's address as its URL, the
  data format REST v2.1 (JSON, sent individually), those events, and **Include HMAC signature** on. Each delivery is
  checked against `X-DocuSign-Signature-1` (HMAC-SHA256 of the body, Base64); a delivery Connect sends again is run
  once. Connect is set up in DocuSign's own pages: turning a workflow on registers nothing.

## Not done

Sending envelopes, templates, voiding and correcting envelopes, tabs, bulk sending, and JWT (server-to-server) sign-in.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, a refusal, and Connect deliveries signed as
DocuSign's validation guide says (made with a tool of our own), with made-up data.
