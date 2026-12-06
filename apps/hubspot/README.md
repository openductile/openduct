# HubSpot

Contacts, their owners and deals in [HubSpot](https://www.hubspot.com)'s CRM.

## Signing in

In HubSpot, **Settings → Integrations → Private Apps → Create a private app**, with the scopes
`crm.objects.contacts.read`, `crm.objects.contacts.write`, `crm.objects.deals.write`, and `crm.objects.owners.read`
for List owners. Copy its access token into a HubSpot credential. Calls, their recordings and notes need the scopes
HubSpot's [calls](https://developers.hubspot.com/docs/api/crm/calls) and
[notes](https://developers.hubspot.com/docs/api/crm/notes) pages list for them.

## Actions

- **Add a contact** (`create_contact`): a new contact with its email, first and last name, phone, company and owner
  (an owner's id from List owners, sent as `hubspot_owner_id`); its id and properties come back. An email HubSpot already has is refused (Add or change a contact, by email, changes that
  contact instead).
- **Add or change a contact, by email** (`upsert_contact`): only the fields given are set (the job title added
  2026-12-04, HubSpot's `jobtitle` property).
- **Change a contact's properties** (`update_contact`): any of its properties by their internal names, your own
  included (its owner is `hubspot_owner_id`); the rest left as they are. Tested with a recorded exchange only (added 2026-12-03).
- **Find a contact by email** (`find_contact`): the contact with this email address, with its email, name, phone,
  company and owner; none when there is no such contact.
- **List contacts** (`list_contacts`): every page.
- **Search contacts** (`search_contacts`): by filters on any property, every page, newest first.
- **Merge two contacts** (`merge_contacts`): one into the other, which is kept; it cannot be undone.
- **Delete a contact for good (a GDPR deletion)** (`forget_contact`): the contact and its links to other records,
  permanently, as HubSpot's GDPR deletion does; it cannot be undone. Needs `crm.objects.contacts.write`. Tested with a
  recorded exchange only (added 2026-12-04).
- **Look up a deal** (`get_deal`): its properties and the ids of its contacts and companies.
- **Look up contacts by id** (`get_contacts`): up to 100 at once.
- **Search deals** (`search_deals`): by filters on any property, every page, newest first.
- **Add a deal** (`create_deal`): its name, amount, stage, pipeline, close date, and the contact it is linked to (added
  2026-12-03).
- **A call's deals** (`call_deals`): the deals a logged call is linked to.
- **Download a call's recording** (`download_recording`): one HubSpot keeps (on api.hubapi.com), kept by the run as a
  file. A calling app's own recording address is fetched directly instead.
- **Add a note to a deal** (`add_note`): on its timeline.
- **Add a note to a contact** (`add_contact_note`): on its timeline.
- **Search companies** (`search_companies`): by words in their name, domain or other searchable details; at most 20.
  Tested with a recorded exchange only (added 2026-12-03).
- **A contact's notes** (`contact_notes`): the notes on its timeline, newest first; every page. Tested with a recorded
  exchange only (added 2026-12-03).
- **List the properties of a kind of record** (`list_properties`): every property of contacts, companies, deals or
  tickets, with its label, type and group. Needs the crm.schemas scope of that kind (such as
  `crm.schemas.contacts.read`). Tested with a recorded exchange only (added 2026-12-03).
- **A company's notes** (`company_notes`): the notes on its timeline, newest first, all or since a time; every page
  (the CRM search, by the note's company). Tested with a recorded exchange only (added 2026-12-03).
- **List owners** (`list_owners`): the people records can be assigned to, with their owner ids and emails.

## Triggers

- **A new contact** (`new_contact`), asked every 5 minutes (crm.objects.contacts.read).
- **A deal won** (`deal_won`), asked every 5 minutes (crm.objects.deals.read): a deal moved to `closedwon`, or to your own pipeline's won stage.
- **A new deal** (`new_deal`), asked every 5 minutes (crm.objects.deals.read): each deal added, in any pipeline and stage,
  with its name, amount, currency, stage, pipeline, dates and owner. Tested with a recorded exchange only (added
  2026-12-04).
- **A call with a recording** (`new_call`), asked every 5 minutes: each call logged with a recording, from HubSpot's
  calling or a connected calling app.

## Tested

Run against a live test account on 2026-11-16 (a HubSpot test account): List contacts, Find a contact by email, Create a
contact and Create a deal worked. The actions and fields added since, and the triggers, are tested against recorded
exchanges only.

Recorded exchanges from HubSpot's documented requests and answers (`tests/`).

A contact's owner on Add a contact was added on 2026-11-28 from HubSpot's API descriptions
(<https://github.com/HubSpot/HubSpot-public-api-spec-collection>, CRM Contacts v3 and CRM Owners v3, read that day)
and its guides (<https://developers.hubspot.com/docs/guides/api/crm/owners>,
<https://developers.hubspot.com/docs/guides/api/crm/properties>) with recorded exchanges only.

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
