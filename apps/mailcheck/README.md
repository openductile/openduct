# Mailcheck

Check that email addresses are real with [Mailcheck](https://www.mailcheck.co): one address at once - as a person
signs up, or before a message goes out - or a whole list as a batch, each with a trust score and whether its mail
server and mailbox exist.

Made by `openduct app from-openapi` from Mailcheck's own API description (mailcheck 1.0.0, OpenAPI 3.0.3),
<https://app.mailcheck.co/openapi.json>, the one its [API reference](https://app.mailcheck.co/docs) shows, read
2026-11-28 - then named and described by hand, in our own words. The description names no licence: it was read for
the facts only.

## Signing in

- **An API key** (`mailcheck`): the key from the **API** section of the Mailcheck dashboard, sent as a bearer token.

## Actions

- **Check an email address** (`check_email`, the default): `trustRate` (0 to 100), `mxExists` (its domain takes
  mail), `smtpExists` (the mailbox answers), `isNotSmtpCatchAll` (the domain does not take every address),
  `isNotDisposable` (not a throwaway address), and the public profiles found (`gravatar`, `githubUsername`,
  `facebook`).
- **Start a check of a list** (`start_batch_check`): gives the check's `name`.
- **Get a list check** (`get_batch_check`): `metadata.processedCount` of `metadata.totalCount`, `done`, and then
  `result.response.url` (where the results are downloaded) or `result.error`.
- **List the list checks** (`list_batch_checks`): every page, up to 10.

Starting a check of a list is a write: a preview shows it and does not send it. The others change nothing, so a
preview runs them for real; each address checked uses the account's credits.

## Triggers

- **A list check is done** (`batch_check_done`): each check that has finished, looked for every 5 minutes. The
  first look notes those done already and runs nothing.

## Not done

- Downloading a finished check's results: the answer gives their address, which an HTTP step can fetch.
- Nothing else of the description is left out: it has these four requests.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API description's schemas with made-up addresses (`tests/`): every action, a
throwaway address, the list over two pages, a refusal, and the trigger's first poll and a check that finished. The
description names no refusal - no status and no wording - so the refusal recorded is a bare 401 and holds no words of
Mailcheck's.

```sh
openduct app check apps/mailcheck --bar 80
openduct app test apps/mailcheck
```
