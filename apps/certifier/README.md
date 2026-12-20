# Certifier

Certificates and badges with [Certifier](https://certifier.io): a credential made, issued and sent to a person
from a template, credentials listed, looked up and searched, templates listed, and who viewed or shared a
credential.

## Source

Written by hand from Certifier's API reference, read on 2026-12-19: Quickstart at
<https://developers.certifier.io/docs/api-reference/quickstart>, Pagination, Versioning, Error Handling and Search
credentials beside it, and the API's description ("Certifier API" 2022-10-26) at
<https://developers.certifier.io/api/openapi.json>. Labels and descriptions are our own words.

## Signing in

An **access token**, made in Certifier under Settings, Developers, Access Tokens (it is shown once). It is sent as
`Authorization: Bearer ...`. Every request also names the API's version, `Certifier-Version: 2022-10-26`, which
Certifier requires.

## Actions

Lists follow Certifier's cursor, 100 a page, up to 1,000 records.

- **Create, issue and send a credential** (`create_and_send_credential`): the template (`group_id`), the person's
  name and email address. Certifier answers 409 when the template does not allow a second credential for the
  same email address, and 402 when the plan's limit is reached; nothing is made or sent then.
- **List credentials** (`list_credentials`).
- **Look up a credential** (`get_credential`).
- **Search credentials** (`search_credentials`): by the recipient's email address (exactly), words in their name,
  a template or a status; all that are given must hold, and at least one must be given.
- **List credential templates** (`list_templates`): Certifier's API still calls a template a group. What Check
  asks.
- **List credential interactions** (`list_interactions`): one credential's, or all.

## Limits

- Making a draft, issuing and sending as separate steps, changing and deleting credentials, designs, recipients'
  own pages and webhooks are not done.
- The search's other operators (`OR`, `NOT`, dates) are not offered.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (a search over two pages, the cursor in the body), a search stopped
for want of anything to search by, and a refusal (409, in the reference's error shape; the words are an example),
with made-up data shaped as the description's schemas.

```sh
openduct app check apps/certifier --bar 80
openduct app test apps/certifier
```
