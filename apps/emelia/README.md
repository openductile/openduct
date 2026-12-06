# Emelia

Outreach in [Emelia](https://emelia.io): campaigns by email and LinkedIn with their contacts and what happened to
them, contact lists, the blacklist, and finding or checking a person's email or mobile number.

Hosts, paths and fields come from Emelia's own API description, <https://docs.emelia.io/openapi/emelia.json> (Emelia
API 2026-10-11, fetched 2026-11-28). It states no licence, so its wording is not reused: the labels and descriptions
here are our own. Written by hand from it. The vendor's documentation: <https://docs.emelia.io/>.

## Signing in

- **An API key** (`emelia`): in Emelia, **Settings → API** (<https://v3.emelia.io/settings/api>), create a key - 48
  letters and digits. It goes on each request as the `Authorization` header, as it is. A key reaches the whole
  account.

## Actions

- Campaigns: **List campaigns** (`list_campaigns`), **Look up a campaign** (`get_campaign`), **Start a campaign**
  (`start_campaign`), **Pause a campaign** (`pause_campaign`), **Get a campaign's numbers** (`get_campaign_stats`).
- A campaign's people: **Add a contact to a campaign** (`add_contact_to_campaign`), **List a campaign's contacts**
  (`list_campaign_contacts`), **Remove a contact from a campaign** (`remove_contact_from_campaign`), **List a
  campaign's activities** (`list_campaign_activities`: replies, opens, clicks, LinkedIn steps; 600 at most a step).
- Contact lists: **List contact lists** (`list_lists`), **Create a contact list** (`create_list`), **List or find a
  list's contacts** (`list_list_contacts`), **Add a contact to a list** (`add_contact_to_list`), **Change a list's
  contact** (`update_list_contact`), **Delete a list's contact** (`delete_list_contact`).
- Finding and checking (these use credits): **Find a person's email** (`find_email`) and **Get an email search's
  result** (`get_email_search`); **Find a person's mobile number** (`find_phone`) and **Get a phone search's result**
  (`get_phone_search`); **Check an email address** (`verify_email`) and **Get an email check's result**
  (`get_email_check`). Each search answers at once with an id; its result is read a few seconds later.
- Blacklist: **Get the blacklist** (`get_blacklist`), **Add to the blacklist** (`add_to_blacklist`), **Remove from
  the blacklist** (`remove_from_blacklist`).
- **List sending mailboxes** (`list_mailboxes`).

## Triggers

- **A new campaign activity** (`new_activity`): each new activity of one campaign, or of some kinds
  (`MAIL_REPLIED`, `LINKEDIN_REPLIED`, `ACCEPTED`...), asked for every ten minutes; Emelia lists the newest first and
  keeps its answer for up to ten minutes.

## Not done

- Emelia's webhooks (`POST /webhook`): its description says a delivery carries "no signature or secret header" and no
  event id, so OpenDuct has nothing to check one by; the trigger polls instead.
- A contact's own custom fields: Emelia takes them as further names in the same flat body, which an app's fixed
  fields do not carry; the named fields (name, email, LinkedIn address, job title, phone, company, website) are sent.
- Left out of the description's 135 operations: making and editing campaigns and their steps, manual tasks, the
  LinkedIn inbox and scraper, connecting mailboxes and warm-up, tracking domains, exports, and the older email-only
  and LinkedIn-only campaign routes.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the description's examples (`tests/`), the refusals in the words its examples give
("Authentication required", "You must have a subscription to start a campaign", "Invalid contact: need either email or
LinkedIn profile", "List not found"), with made-up people on reserved domains.

```sh
openduct app check apps/emelia
openduct app test apps/emelia
```
