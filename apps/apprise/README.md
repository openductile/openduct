# Apprise

Your [Apprise API](https://github.com/caronc/apprise-api) server: one message sent at once to every channel saved
under a configuration - or only those of chosen tags - from e-mail and Telegram to ntfy, Pushover, Slack, Discord,
Matrix and a hundred more; or to addresses given with the message; and the channels a configuration holds.

## Source

Written by hand from the Apprise API's OpenAPI description, `swagger.yaml` in `github.com/caronc/apprise-api`
(version 2.2.0, read on 2026-12-04), its README (<https://github.com/caronc/apprise-api#api-details>: tags, answer
codes, Basic Auth), and `apprise_api/api/views.py` for its answers in JSON. Labels and descriptions are our own words.

## Signing in

- **No sign-in** (`apprise_open`): the server's address, as Apprise API runs by default.
- **User name and password** (`apprise_basic`): with `APPRISE_AUTH_REQUIRED=yes` - the administrator
  (`APPRISE_USER`, `APPRISE_PASSWORD`) or a configuration's own login.

Each call asks for answers in JSON.

## Actions

- **Send to a configuration's channels** (`notify`): to every channel saved under a configuration's `key`
  (`apprise` when empty), or only those whose tags match `tag` - a comma for OR (`email, telegram`), a space for AND
  (`devops urgent`). `type` is `info`, `success`, `warning` or `failure`. The result: `sent`, and the server's `log`.
  When a channel could not be reached, or no tag matched, the step fails with Apprise's reason.
- **Send to addresses given** (`notify_urls`): to Apprise addresses given with the message (`tgram://...`,
  `ntfys://...`), without a saved configuration.
- **A configuration's channels** (`list_channels`): each saved address, its secrets hidden, with its `tags`.

## Not done

Saving, moving or removing configurations, attachments, reminders, logins, the server's health and metrics.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a message to three tagged
channels, a tag no channel has (refused), a message to an address given with a password sign-in, and the channels of a
configuration.

```sh
openduct app check apps/apprise --bar 80
openduct app test apps/apprise
```
