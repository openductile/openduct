# GetResponse

Contacts, lists, tags, segments and newsletters in [GetResponse](https://www.getresponse.com), and its transactional
emails.

Hosts, paths and fields come from GetResponse's official PHP SDK, which GetResponse makes from its API description:
<https://github.com/GetResponse/sdk-php/tree/a255de23ede4> (operations and models) and
<https://github.com/GetResponse/sdk-php-client/tree/363323335cb5> (how a request is signed, paged and filtered), both
under the MIT licence, fetched 2026-11-28. **GetResponse's own description and reference
(<https://apireference.getresponse.com/open-api.json>, <https://apidocs.getresponse.com/v3>) were not read
for this app**, and the SDK was last changed in August 2023: the app holds to what the SDK shows, and should be read
against the description. The labels and descriptions here are our own words. Written by hand.

## Signing in

- **An API key** (`getresponse`): the API key of the GetResponse account. It goes in the header
  `X-Auth-Token: api-key <key>`; enter the key alone.

## Actions

GetResponse calls a contact list a *campaign*: a list's id is its `campaignId`.

- **Look up the account** (`get_account`).
- Lists: **List the lists** (`list_lists`), **Look up a list** (`get_list`), **Add a list** (`create_list`).
- Contacts: **Find contacts** (`list_contacts`: by list, email or name, newest first), **Look up a contact**
  (`get_contact`), **Add a contact** (`create_contact`), **Change a contact** (`update_contact`), **Delete a contact**
  (`delete_contact`), **Tag a contact** (`add_contact_tags`), **Set a contact's custom fields**
  (`set_contact_custom_fields`), **List a contact's activities** (`list_contact_activities`).
- **List tags** (`list_tags`), **Add a tag** (`create_tag`), **List custom fields** (`list_custom_fields`), **List
  sender addresses** (`list_from_fields`).
- Newsletters: **List newsletters** (`list_newsletters`), **Look up a newsletter** (`get_newsletter`), **Send a
  newsletter** (`create_newsletter`: now or later; to lists, segments or contacts), **Send a newsletter draft**
  (`send_newsletter_draft`), **Cancel a newsletter** (`cancel_newsletter`).
- Segments: **List segments** (`list_segments`), **List a segment's contacts** (`list_segment_contacts`).
- **Send a transactional email** (`send_transactional_email`).

Lists read 100 a page; the next page is taken from the `CurrentPage` and `TotalPages` headers of each answer.

## Triggers

- **A new contact** (`new_contact`): each contact newly in the account, or in one list, asked for every five minutes
  (`GET /v3/contacts`, newest first).

## Not done

- GetResponse MAX (the enterprise accounts at `api3.getresponse360.com` and `.pl`, which also take an `X-Domain`
  header) and the SDK's other sign-in, a bearer access token: the app signs in with an API key at `api.getresponse.com`.
- GetResponse's callbacks (its webhooks), which the SDK does not describe; the trigger polls.
- Writing custom fields and segments, autoresponders, forms and landing pages, imports, webinars, shops and
  products, statistics, attachments on newsletters and transactional emails.
- Whatever GetResponse has added to its API since the SDK was last changed.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the SDK's operations, models and documented examples (`tests/`), with made-up people on
reserved domains. The recorded refusal has the shape the API answered with on 2026-11-28 (`httpStatus`, `code`,
`codeDescription`, `message`); its words are made up.

```sh
openduct app check apps/getresponse --bar 80
openduct app test apps/getresponse
```
