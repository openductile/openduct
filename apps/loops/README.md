# Loops

Contacts, events and transactional emails in [Loops](https://loops.so), the email service for software companies.

Hosts, paths and fields come from Loops' own API description, <https://app.loops.so/openapi.json> (Loops OpenAPI Spec
1.24.0, OpenAPI 3.1; fetched 2026-11-28). It states no licence, so its wording is not reused: the labels and
descriptions here are our own. Written by hand. The vendor's API reference:
<https://loops.so/docs/api-reference/intro>.

## Signing in

- **An API key** (`loops`): in Loops, **Settings → API**, generate a key. It goes as a bearer token.

## Actions

- **Check the API key** (`test_api_key`).
- Contacts: **Add a contact** (`create_contact`), **Add or change a contact** (`update_contact`: by email or your own
  id), **Set a contact's properties** (`set_contact_properties`: any property, custom ones among them, as one
  record), **Find a contact** (`find_contact`), **Delete a contact** (`delete_contact`), **Look up whether a contact
  is suppressed** (`get_suppression`), **Take a contact off the suppression list** (`remove_suppression`).
- **List contact properties** (`list_contact_properties`), **Add a contact property** (`create_contact_property`),
  **List mailing lists** (`list_mailing_lists`).
- **Send an event** (`send_event`): what starts a workflow in Loops.
- Transactional email: **Send a transactional email** (`send_transactional_email`), **List transactional emails**
  (`list_transactional_emails`), **Look up a transactional email's figures** (`get_transactional_email_metrics`).
- Campaigns and workflows: **List campaigns** (`list_campaigns`), **Look up a campaign** (`get_campaign`), **Look up a
  campaign's figures** (`get_campaign_metrics`), **List workflows** (`list_workflows`).

## Not done

- Triggers. Loops signs its webhooks the Standard Webhooks way (<https://loops.so/docs/webhooks>, read 2026-11-28):
  HMAC-SHA256 over `{webhook-id}.{webhook-timestamp}.{body}` with the signing secret's base64-decoded bytes (after
  `whsec_`), given as `v1,<base64>` in `webhook-signature`. OpenDuct's webhook check cannot yet put a header's value
  (the `webhook-id`) into what is signed, nor decode a base64 secret, so no trigger is offered; and the API has no
  list of contacts or of sent emails to poll.
- Custom properties as inputs of their own on **Add a contact**: a contact's properties sit at the top of the request
  beside the email, and a definition cannot join a record into the body, so they are given whole with **Set a
  contact's properties**.
- Attachments and the `Idempotency-Key` header on transactional emails and events; writing campaigns, workflows,
  email messages, themes, footers, components and uploads; audience segments; dedicated IPs.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API description's requests and answers (`tests/`), with made-up people on reserved
domains. The words of the recorded refusals are made up in the shape the description gives.

```sh
openduct app check apps/loops --bar 80
openduct app test apps/loops
```
