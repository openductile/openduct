# HighLevel

Contacts, opportunities, messages and appointments of a [HighLevel](https://www.gohighlevel.com) sub-account (a
location): make and change contacts, tag them, add notes and tasks, start a workflow, move deals along, send a text or
an email, and book appointments; read the sub-account's details, its phone numbers, its workflows, and every message
it sent and received.

Made with `openduct app from-openapi` from HighLevel's own API descriptions in
<https://github.com/GoHighLevel/highlevel-api-docs> at commit `0af86a4cbd48` (fetched 2026-11-27, CC0-1.0):
`apps/contacts.json`, `apps/opportunities.json`, `apps/conversations.json` and `apps/calendars.json`, joined into one;
the sign-in from `docs/oauth/Authorization.md` and `docs/oauth/Scopes.md` there. The API reference:
<https://marketplace.gohighlevel.com/docs/>. Requests go to `services.leadconnectorhq.com` with the API version each
part of the API asks for (`2021-07-28` for contacts and opportunities, `2021-04-15` for conversations and calendars).

## Signing in

- **A private integration token** (a HighLevel credential): in the sub-account's settings, under **Private
  Integrations**, make one with the scopes the actions need (contacts, opportunities, conversations and messages,
  calendars and their events); copy its token, and the sub-account's id (its location id, shown in its settings).
  Actions that name the sub-account use this id unless a step gives another.
- **Sign in with HighLevel** (a HighLevel sign-in): whoever adds the credential creates an app in the
  [HighLevel Marketplace](https://marketplace.gohighlevel.com) (**My Apps → Create App**), with the callback address
  shown in the credential's form (`https://<your studio>/oauth/callback`) as its redirect URL and the scopes
  `contacts.readonly`, `contacts.write`, `opportunities.readonly`, `opportunities.write`, `conversations.readonly`,
  `conversations/message.readonly`, `conversations/message.write`, `calendars.readonly`, `calendars/events.readonly`,
  `calendars/events.write`; then types its client ID and secret into the credential, **Connects** and picks the
  sub-account; tokens last a day and are renewed. With this sign-in, steps give the sub-account's id
  (`location_id`) themselves.

## Actions

- **Create a contact** (`create_contact`, the default), **Look up a contact** (`get_contact`), **Change a contact**
  (`update_contact`), **Create or change a contact** (`upsert_contact`: by email or phone), **Remove a contact**
  (`delete_contact`), **Find a contact by email or phone** (`find_contact`).
- **Search contacts** (`search_contacts`): HighLevel's advanced search, its body as HighLevel's search documentation
  writes it (`locationId`, `query`, `filters`, `sort`, `page`, `pageLimit`). It reads only.
- **List contacts with a tag** (`list_contacts_with_tag`): every contact with the tag (500 a page, every page), with
  their phone, email, time zone, state and do-not-disturb settings.
- **Tag a contact** (`add_tags`), **Take tags off a contact** (`remove_tags`), **Add a note to a contact**
  (`add_note`), **Add a task for a contact** (`add_task`), **Add a contact to a workflow** (`add_to_workflow`).
- **Create an opportunity** (`create_opportunity`), **Look up** (`get_opportunity`) and **Change an opportunity**
  (`update_opportunity`), **Mark an opportunity won or lost** (`set_opportunity_status`), **Search opportunities**
  (`search_opportunities`: every page, up to 1,000), **List pipelines** (`list_pipelines`).
- **Send a message** (`send_message`): a text, email, WhatsApp or other message to a contact.
- **Search conversations** (`search_conversations`): also by who wrote last (`last_message_direction`: `inbound` is a
  conversation waiting for an answer), the last message's kind and whether it was automated, ordered by the last
  message's date. **List a conversation's messages** (`list_messages`: every page).
- **List the sub-account's messages** (`export_messages`): every message between two times, of one channel or all,
  each with its direction and state (`delivered`, `failed`, `undelivered`, `opt_out` ...); every page.
- **Book an appointment** (`create_appointment`), **List appointments** (`list_appointments`), **List a calendar's
  free times** (`get_free_slots`), **List calendars** (`list_calendars`).
- **Look up the sub-account** (`get_location`): its name, address, website, phone, time zone and settings.
- **List the sub-account's phone numbers** (`list_phone_numbers`): each number's kind (local, toll-free, mobile),
  whether it texts, and where it came from.
- **List workflows** (`list_workflows`): each workflow's id, name and status.

The private integration token needs the scopes of the actions a workflow uses; the three reads above need
`locations.readonly`, `phonenumbers.read` and `workflows.readonly` (the sign-in with HighLevel asks for them, so a
workspace connected before they were added connects again to use them).

A refusal fails the step in HighLevel's words (`message`, a text or a list).

## Not done

- **Triggers.** HighLevel sends its events (a contact made, an inbound message, an appointment booked ...) to a
  Marketplace app's webhook, signed with HighLevel's private key (`x-wh-signature`, RSA with SHA-256, checked with the
  public key it publishes). OpenDuct's webhook triggers check HMAC signatures and shared tokens only, so these are not
  here yet; a workflow's own webhook can take them, unchecked.
- **Send a message**: HighLevel's description marks `subType` and `status` as needed; they are inputs to give where
  HighLevel asks for them.
- Search contacts takes HighLevel's search body as it is: its fields are not in HighLevel's description.
- File uploads (message attachments), invoices, payments, products, social posting, funnels and the rest of the
  API's parts.
- **What HighLevel's API does not give** (its published description, `0af86a4cbd48`): a number's texting registration
  (A2P 10DLC brand and campaign, toll-free verification) - HighLevel shows it in the sub-account's Trust Center only;
  why a message failed (a message's record has its state, not the carrier's error code); and changes to what a
  workflow does (workflows are listed, and a contact can be added to one, nothing more).

## Tested

Run against a live test account on 2026-12-07 - a trial sub-account, with a private integration token - reads only:
`get_location`, `list_phone_numbers`, `list_workflows`, `export_messages`, `search_conversations` with
`last_message_direction` and `sort_by`, `list_contacts_with_tag`, `search_opportunities` and `list_pipelines` answered
as the recordings have it. The opportunity search takes `location_id` with the `2021-07-28` version this app sends
(`locationId` is refused then, and taken with version `v3`). No write was run. Otherwise tested against recorded
exchanges.

Recorded exchanges (`tests/`): those made from the descriptions' schemas, and by hand the opportunity search's last
page, the sub-account's id from the credential, a contact made signed in with HighLevel, and refusals in HighLevel's
words.

```sh
openduct app check apps/highlevel --bar 80
openduct app test apps/highlevel
```
