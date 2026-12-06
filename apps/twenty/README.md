# Twenty

[Twenty](https://twenty.com), the open-source CRM, in its cloud or on your own server: a record read or changed by
its id, and each record created, changed or deleted, as it happens.

## Source

Written by hand from Twenty's documentation, read on 2026-12-04: the APIs page
(<https://docs.twenty.com/developers/extend/api>: base addresses, API keys, `/rest/`) and the webhooks page
(<https://docs.twenty.com/developers/extend/webhooks>: events, the signature headers, `{timestamp}:{payload}`
signed with HMAC SHA256). Twenty has no fixed API reference - each workspace's is in its API playground - so what
those pages leave out was read in Twenty's source (<https://github.com/twentyhq/twenty>, `packages/twenty-server`):
a record's address `/rest/<objects>/<id>`, the answer `{data: {<object>: {...}}}`, and the delivery itself, which
carries `eventName`, `eventId`, `objectMetadata`, `record` and `updatedFields` (the webhooks page shows a shorter
example). The timestamp is in milliseconds. Labels and descriptions are our own words.

## Signing in

**An API key**: Settings → Developers → API → **Create API key**, with a role that may read and change the objects
your workflows touch; it is shown once. It is sent as `Authorization: Bearer ...`. For a Twenty on your own server,
give its address (`https://crm.example.com`); Twenty's cloud (`https://api.twenty.com`) otherwise.

## Actions

- **Get a record** (`get_record`): one record by its object's plural API name (`companies`, `people`,
  `opportunities`, your own) and its id, with its fields as Twenty names them - `name`, `emails.primaryEmail`,
  `amount.amountMicros`, `companyId` ...
- **Change a record** (`update_record`): some of its fields, by their API names; the others are left as they are.

## Triggers

- **A record created, changed or deleted** (`record_changed`): each record event of the workspace - such as
  `opportunity.updated` or `company.created` - signed with the webhook's secret: the record as it is now
  (`record`), the event (`eventName`), the object (`objectMetadata.nameSingular`) and, for a change, which fields
  changed (`updatedFields`). Twenty sends every event to the webhook; those in `events` (separated by commas; all
  when empty) run. Add the webhook in Twenty (Settings → Developers → Webhooks → Create webhook, this workflow's
  address as the URL) and copy its secret into the credential.

## Not done

- Finding records with a filter, and creating or deleting them: the filter's syntax is not in Twenty's
  documentation pages.
- The GraphQL API and the metadata API (objects and fields).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a company and a person read (cloud
and own server), an opportunity changed, a refusal in Twenty's words, a signed delivery, a forged one, and an event not
chosen.

```sh
openduct app check apps/twenty --bar 80
openduct app test apps/twenty
```
