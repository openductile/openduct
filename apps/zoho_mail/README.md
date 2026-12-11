# Zoho Mail

A Zoho Mail mailbox: its folders and emails listed and searched, an email's content and attachments read (an
attachment kept by the run as a file), and emails sent - such as each invoice that comes in filed in a drive, or a
reply sent when an order is shipped.

## Source

Written by hand from Zoho Mail's REST API reference, <https://www.zoho.com/mail/help/api/>, read on 2026-12-04: the
data centres and the `Zoho-oauthtoken` header (getting-started-with-api.html), Get all user accounts, Get all folders,
List emails (`messages/view`), Search emails (`messages/search`), Get email content, Get attachment info, Get
attachment content, Send an email, their scopes, and the `{status: {code, description}, data: {moreInfo}}` refusals;
Zoho's accounts servers from <https://www.zoho.com/accounts/protocol/oauth/multi-dc.html>. Labels and descriptions are
our own words.

## Signing in

**One data centre at a time.** A Zoho mailbox is held in one of Zoho's data centres, and its tokens and mail are asked
for there: pick the sign-in for yours - `zoho_mail` (zoho.com), `zoho_mail_eu`, `zoho_mail_in`, `zoho_mail_au`,
`zoho_mail_jp`, `zoho_mail_ca` (zohocloud.ca), `zoho_mail_sa`, `zoho_mail_ae` or `zoho_mail_cn`. The address you sign
in to Zoho Mail at says which (mail.zoho.eu is the European one). Zoho's UK data centre is not offered: Zoho Mail's
reference gives no mail address for it.

Whoever adds the credential registers a server-based client at the [Zoho API console](https://api-console.zoho.com) of
that data centre, with the redirect URI shown in the credential's form, types its client ID and secret into the
credential, and presses **Connect**. The sign-in asks for `ZohoMail.accounts.READ`, `ZohoMail.folders.READ`,
`ZohoMail.messages.READ` and `ZohoMail.messages.CREATE` only.

Every action needs the mail account's id: **List my mail accounts** gives it (`accountId`), and **List folders** gives
each folder's `folderId`.

## Actions

- **List emails** (`list_emails`, the default): in a folder, all, read or unread, or only those with attachments,
  newest first; up to 1,000.
- **Search emails** (`search_emails`): with Zoho Mail's search words, as `entire:invoice`, `sender:billing@shop.example`
  or `has:attachment`; up to 1,000.
- **Read an email** (`get_email_content`): its content, as HTML.
- **List an email's attachments** (`list_attachments`), **Download an attachment** (`download_attachment`, as a file).
- **Send an email** (`send_email`): from one of the account's addresses, HTML or plain text, with Cc and Bcc. Zoho's
  reference shows no answer for a sent email, so the step gives only `sent: true`.
- **List my mail accounts** (`list_accounts`), **List folders** (`list_folders`).

## Triggers

- **A new email** (`new_email`) in a folder - only those with attachments when asked - asked every 5 minutes.

## Not done

- Sending with attachments (Zoho takes them through a separate upload first), moving, flagging, labelling and deleting
  emails, folders and labels managed, and the organisation admin's actions.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - accounts and folders (the second
through the European data centre), emails listed and searched, an email read, attachments listed and downloaded, an
email sent, a new email polled, and a refusal in Zoho's words.

```sh
openduct app check apps/zoho_mail --bar 80
openduct app test apps/zoho_mail
```
