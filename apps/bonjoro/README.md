# Bonjoro

Bonjoro personal video messages: a greet (a video to record for someone) added and listed, a greet's events, the
team's campaigns, profiles and numbers.

## Source

Written by hand from the API description embedded in https://vimily.github.io/bonjoro-api-docs/ (OpenAPI 3.0.0,
"Bonjoro API V2" 1.0.0, read 2026-12-19). Labels and descriptions are our own words.

## Signing in

- **API token**: a Bonjoro API access token, sent as a bearer token.

The description says a token is of type `Bearer` and comes from `POST /api/v2/oauth/2/token` (grants `password`,
`client_credentials` and `authorization_code`, with a client id and secret). It does not say where a client is
registered, nor does it define the "OAuth" scheme its operations name, so this app asks for a token you already
have.

## Actions

- **Add a greet** (`create_greet`): `profiles` is a list of emails (or profile ids), up to 200, with an assignee, a
  note, a campaign, a message template and custom attributes if you like. It adds a task for a team member to
  record a video; nothing is sent to the person yet.
- **List greets** (`list_greets`): every page; only `open`, `closed` or `sent` ones, one assignee's, one profile's,
  or those whose person matches a search.
- **List a greet's events** (`get_greet_events`).
- **List campaigns** (`list_campaigns`).
- **List profiles** (`list_profiles`).
- **Look up the team's numbers** (`get_stats`): what Check asks.

## Limits

- Lists follow the `next_page_url` each page gives. The description shows no example of one.
- The description contradicts itself in two places, and neither was checked against Bonjoro: it gives a greet's
  events the shape of the greets list (the action declares no output), and titles the profiles call "paginated"
  while giving one profile as its answer (the action reads either).
- Message templates, recordings, replies, results, automations and users are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (profiles in both shapes) and two refusals (400 and 401), with made-up
data shaped as the description's schemas and examples.

```sh
openduct app check apps/bonjoro --bar 80
openduct app test apps/bonjoro
```
