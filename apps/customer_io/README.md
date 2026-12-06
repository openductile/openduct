# Customer.io

People, their events and segments in [Customer.io](https://customer.io), and its transactional messages and
API-triggered broadcasts.

Hosts, paths and fields come from Customer.io's own API descriptions,
<https://docs.customer.io/files/journeys-track.json> (Track API 1.0.0) and
<https://docs.customer.io/files/journeys-app.json> (App API 1.0.0), both OpenAPI 3.1, fetched 2026-11-28; the
trigger's signature from <https://docs.customer.io/journeys/webhooks/> (read 2026-11-28). They state no licence, so
their wording is not reused: the labels and descriptions here are our own. Written by hand. The vendor's API
reference: <https://docs.customer.io/integrations/api/>.

## Signing in

- **A private key** (`customer_io`): a private key (`sk_...`) from Customer.io's API Credentials page
  (<https://fly.customer.io/settings/api_credentials>). It goes as a bearer token to both of Customer.io's APIs: the
  App API (`api.customer.io`: reading, sending) and the Track API (`track.customer.io`: people, events, segments'
  members). For an account in the EU region, set **region** to `eu`: `api-eu.customer.io` and `track-eu.customer.io`
  are used instead. The trigger also needs a reporting webhook's **signing key**.

## Actions

- People (Track API): **Add or change a person** (`save_person`), **Delete a person** (`delete_person`), **Suppress a
  person** (`suppress_person`), **Unsuppress a person** (`unsuppress_person`), **Merge two people** (`merge_people`).
- Events (Track API): **Record an event for a person** (`track_event`), **Record an event for a visitor**
  (`track_anonymous_event`), **Send in a form's answers** (`submit_form`).
- Segments: **List segments** (`list_segments`), **Add a manual segment** (`create_segment`), **List a segment's
  people** (`list_segment_members`), **Add people to a segment** (`add_to_segment`), **Take people out of a segment**
  (`remove_from_segment`).
- Sending: **Send a transactional email** (`send_email`), **Send a transactional text message** (`send_sms`), **Send a
  broadcast** (`trigger_broadcast`).
- Reading: **Find people by email** (`find_people_by_email`), **Search people** (`search_people`: by a filter), **Look
  up a person** (`get_person`), **List a person's segments** (`list_person_segments`), **List the messages sent to a
  person** (`list_person_messages`), **Look up a message** (`get_message`), **List campaigns** (`list_campaigns`),
  **List broadcasts** (`list_broadcasts`), **List transactional messages** (`list_transactional_messages`).

The Track API answers a write with an empty record; those actions give a small record of their own (`saved: true`).

## Triggers

- **Something happens to a message or a subscription** (`message_event`): each event of a reporting webhook - an
  email sent, delivered, opened, clicked, bounced; a person subscribed or unsubscribed; the same for texts, push and
  the rest - or only those of one kind (`object_type`) or of some metrics. The webhook is made in Customer.io
  (**Integrations → Reporting webhooks**) with the workflow's address, and its signing key goes in the credential.
  Each delivery is checked against `X-CIO-Signature`: HMAC-SHA256 of `v0:<X-CIO-Timestamp>:<body>`, hex; one older
  than five minutes is refused.

## Not done

- The trigger does not make the webhook itself: `POST /v1/reporting_webhooks` does not answer with the signing key,
  which is shown only in Customer.io's pages.
- The legacy sign-in of the Track API (a site ID and Track API key as HTTP basic), service-account tokens, and public
  keys (`pk_`).
- Attachments on a transactional email; push, in-app, inbox and WhatsApp transactional messages; devices; the Track
  API's v2 batch; objects and relationships; newsletters, snippets, collections, exports and imports; campaign and
  broadcast figures.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API descriptions' requests and answers (`tests/`), with made-up people on reserved
domains; the trigger's deliveries are signed with a tool of our own as Customer.io's page says. The words of the
recorded refusals are made up in the shape the descriptions give.io account.

```sh
openduct app check apps/customer_io --bar 80
openduct app test apps/customer_io
```
