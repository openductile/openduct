# Dotloop

Dotloop real estate transactions: a profile's loops (deals) listed and looked up, with a loop's details, the people
in it and its folders.

## Source

Written by hand from Dotloop's developer guide, "Public API Version 2" (https://dotloop.github.io/public-api/, read
2026-12-19): Authentication, Endpoint, Profiles, Loop Summaries, Loop Details, Loop Folders, Loop Participants and
Client Errors. Labels and descriptions are our own words.

## Signing in

A person signs in at Dotloop (OAuth 2.0), through a client of your own:

1. Ask Dotloop for API access at http://info.dotloop.com/developers. Dotloop issues a **client id** and a **client
   secret**; give it, as the redirect address, the one the credential's form shows.
2. Add a Dotloop credential with the client id and secret, then **Connect**. What the client may do (`profile:*`,
   `loop:*`, ...) is set by Dotloop for the client; the sign-in asks for no scopes of its own.

A token lasts about 12 hours and is renewed with its refresh token. Renewing makes the token before it invalid.

## Actions

- **List profiles** (`list_profiles`): what Check asks. Every other action asks for a profile's id.
- **List loops** (`list_loops`): every page of 100 (up to 2,000); `sort` such as `updated:desc`; `filter` such as
  `updated_min=<time>` or `transaction_status=<status>`; with each loop's details if `include_details`.
- **Look up a loop** (`get_loop`).
- **Look up a loop's details** (`get_loop_detail`): sections and fields under Dotloop's own names, with spaces -
  `Property Address` > `Street Name`, `Financials` > `Purchase/Sale Price` - every value text.
- **List a loop's participants** (`list_participants`): `fullName`, `email`, `role`, and more fields that differ by
  participant (`Phone`, `Company Name`, ...).
- **List a loop's folders** (`list_folders`): with their documents if `include_documents`.

Every answer is wrapped in `data`; the actions give what is inside.

## Limits

- **Not checked against Dotloop**: the guide shows the token request's values in the token address's query
  (`POST https://auth.dotloop.com/oauth/token?grant_type=...&code=...`, the client as HTTP basic); the sign-in here
  sends them as a form, with the client as HTTP basic.
- A loop merged into another answers 301 with the new loop's path in `Location`; that is not followed here by any
  means of the app's own.
- Dotloop's webhooks (subscriptions for `LOOP_CREATED`, `LOOP_UPDATED`, `LOOP_MERGED`, the `LOOP_PARTICIPANT_...`
  and `CONTACT_...` events and those of profiles and users) have no trigger here. There is no event for a signed
  document.
- Creating and changing loops, Loop-It, documents, tasks, activities, contacts and templates are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action and a refusal (400, the guide's own example), with made-up data shaped
as the guide's examples.

```sh
openduct app check apps/dotloop --bar 80
openduct app test apps/dotloop
```
