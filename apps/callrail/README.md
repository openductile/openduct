# CallRail

CallRail call tracking: the calls a business got, with who called and from which campaign; its text conversations,
leads and companies; and a text sent to a customer.

## Source

Written by hand from CallRail's API v3 reference (https://apidocs.callrail.com/, read 2026-12-19). Labels and
descriptions are our own words.

## Signing in

- **API key**: a key of your CallRail user. It sees what that user sees. Sent as `Authorization: Token token=...`.
- **Account id**: the number after `/a/` in the address your browser shows on CallRail's dashboard, or the `ACC...`
  id that **List accounts** gives.

## Actions

- **List calls** (`list_calls`, the default): newest first, every page (250 a page, by CallRail's relative paging,
  up to 5,000). **With no dates it gives the last 7 days** (`date_range` is `recent` by default); give another
  `date_range`, or `start_date` and `end_date`. Only one company's, inbound or outbound, answered, missed or
  voicemail, or of a lead status, if you say. CallRail gives a call's source, tags and the like only when asked:
  `fields` names them, and when empty asks for `source, source_name, tags, lead_status, company_id, company_name`.
- **Look up a call** (`get_call`): one call, with the same `fields`.
- **List text conversations** (`list_text_messages`): each with its two latest messages; of the last 7 days unless
  `date_range` says.
- **Send a text message** (`send_text_message`): `company_id`, the customer's number and up to 140 characters; from
  a tracking number (optional once a conversation with the customer exists), with a picture's public address if you
  like. US and Canadian numbers. CallRail allows person-to-person messages only - no bulk or automated messaging -
  and adds opt-out words to a first text that has none. It gives the conversation back.
- **List leads** (`list_leads`): or the lead with a phone number or an email.
- **List companies** (`list_companies`).
- **List accounts** (`list_accounts`): what Check asks.

## Limits

- 1,000 requests an hour and 10,000 a day; 150 texts an hour and 1,000 a day (CallRail's defaults).
- Form submissions, tags, trackers, users, outbound calls, call summaries and CallRail's webhooks are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action and a refusal (403, in CallRail's own words), with made-up data shaped
as the reference's examples; calls are recorded over two pages by `next_page`, leads over two numbered pages.

```sh
openduct app check apps/callrail --bar 80
openduct app test apps/callrail
```
