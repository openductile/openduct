# Mailchimp

Audiences and their contacts in [Mailchimp](https://mailchimp.com).

## Signing in

In Mailchimp, **Profile → Extras → API keys → Create A Key**. In a Mailchimp credential, give the key and its data
center: the part after the dash at its end (a key ending `-us21` is in `us21`).

## Actions

- **Add a contact to an audience** (`add_contact`): subscribed, or pending (Mailchimp sends a confirmation first).
- **Add or update a contact, by email** (`upsert_contact`): their name or other merge fields (a link or a date for
  the emails to use) changed, or the person added with the status given for a new one; someone who unsubscribed stays
  so (Mailchimp's *Add or update list member*, read 2026-12-04; tested with recorded exchanges only, added 2026-12-04).
- **Tag a contact** (`tag_contact`): tags put on or taken off a person, by the contact's member id (which *Add a
  contact*, *Add or update a contact* and the new-subscriber trigger give; Mailchimp takes no address here)
  (Mailchimp's *Add or remove member tags*, read 2026-12-04; tested with recorded exchanges only, added 2026-12-04).
- **Draft an email campaign** (`draft_campaign`): a regular campaign to an audience, or one of its saved segments or
  tags, with its subject, preview text, sender and HTML content, left as a draft in Mailchimp's Campaigns to look over
  and send there (written from Mailchimp's references "Add campaign" and "Set campaign content", read 2026-12-04;
  tested with recorded exchanges only).
- **List campaigns** (`list_campaigns`): drafts, scheduled or sent, newest first, up to 1,000. **Read a campaign's
  content** (`get_campaign_content`): its HTML and plain text - such as each draft tested before it goes out (written
  from Mailchimp's references "List campaigns" and "Get campaign content", read 2026-12-04; tested with recorded
  exchanges only).
- **List audiences** (`list_audiences`): their ids, for the actions above.

## Triggers

- **A new subscriber** (`new_subscriber`), asked every 5 minutes: each person who joins an audience.

## Tested

Run against a live test account on 2026-11-16 (a Mailchimp account): List audiences worked; Add a contact was refused
for an example.com address, in Mailchimp's words. Adding a real address, the actions added since, and the triggers are
tested against recorded exchanges only.

Recorded exchanges from Mailchimp's documented requests and answers (`tests/`).

Add or update a contact and Add or remove a contact's tags were added on 2026-11-28 from Mailchimp's API description
(<https://api.mailchimp.com/schema/3.0/Swagger.json?expand>, version 3.0.91, read that day; the reference:
<https://mailchimp.com/developer/marketing/api/list-members/>) with recorded exchanges only.

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
