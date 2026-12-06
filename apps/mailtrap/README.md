# Mailtrap

Emails tested in a [Mailtrap](https://mailtrap.io) Email Sandbox before they reach anyone: sent into a sandbox (where
they are caught and kept, never delivered), read back, scored for spam, and their HTML checked against the email
programs people use - such as each draft newsletter tested before it goes out.

## Source

Written by hand from Mailtrap's own API descriptions, read on 2026-12-04: the Email Sandbox API
(<https://docs.mailtrap.io/api-docs/email-sandbox>: sandboxes, messages, the spam report and the HTML check, and the
`{error}` / `{errors}` refusals) and the Sandbox Send API (`POST https://sandbox.api.mailtrap.io/api/send/{sandbox_id}`
and its `{success: false, errors: [...]}` refusals), as published in github.com/mailtrap/mailtrap-openapi (commit
0074b71754b749dadf139faf455c01db5cb4490c). Labels and descriptions are our own words.

## Signing in

**An API token**: in Mailtrap, **Settings → API Tokens → Add Token**, with access to the sandbox (or its project).
Each action names the sandbox by its id: **List sandboxes** gives it, and it is in the sandbox's address in Mailtrap.

## Actions

- **Send an email into a sandbox** (`send_to_sandbox`, the default): text, HTML or both; nothing is delivered, so a
  made-up To address is fine. Gives back one message id for each recipient - not the id the sandbox lists it by, so
  find it with **List a sandbox's emails** and a mark in its subject.
- **List a sandbox's emails** (`list_messages`): newest first, or only those whose subject or recipient holds a word;
  up to 300.
- **Read a sandbox email** (`get_message`): with the blocklist report of the sending address.
- **Score an email for spam** (`spam_report`): its `Score`, the `Threshold` (5) above which it counts as `Spam`, and
  each rule that added to it.
- **Check an email's HTML** (`html_check`): each part of the HTML some email programs do not show as meant, with the
  line, the rule and the programs.
- **List sandboxes** (`list_sandboxes`).

## Triggers

None: Mailtrap's sandbox has no webhooks for caught emails.

## Not done

- Mailtrap's Email Sending (the live delivery service), bulk sending, contacts, templates managed, attachments,
  forwarding, and projects and sandboxes made or emptied.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - sandboxes listed, an email sent
into one, its emails listed and read, a spam score and an HTML check, and two refusals in Mailtrap's words (a send
missing its parts, a token that is not valid).

```sh
openduct app check apps/mailtrap --bar 80
openduct app test apps/mailtrap
```
