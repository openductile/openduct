# Close

Leads, contacts, opportunities, tasks, notes, calls, emails and text messages in [Close](https://www.close.com): records found, added and changed, deals moved along, emails and texts sent.

Made by `openduct app from-openapi` from Close's API description, <https://developer.close.com/openapi.json> (OpenAPI 3.1), fetched on 2026-11-28, then finished by hand. The description names no licence, so every label and description here is in our own words. The vendor's API reference: <https://developer.close.com/>.

## Signing in

- **An API key** (`close`): in Close, **Settings → Developer → API Keys → New API Key**. It is sent as the user name of HTTP basic, with no password, as Close asks.
- **Sign in with Close** (`close_oauth`): a sign-in at Close (OAuth 2.0, scopes `all.full_access` and `offline_access`). Once for the installation, its admin registers an OAuth app with Close as <https://developer.close.com/api/overview/oauth-authentication> says, gives it the callback address shown under **Settings → App sign-ins**, and enters the client id and secret there. Each workspace then connects its own Close account under Credentials.

## Good to know

- A lead is a company; its contacts are its people. A contact, an opportunity, a task and every activity belong to a lead.
- An opportunity's value is in cents, with what it is for (`one_time`, `monthly`, `annual`).
- **Send or log an email** and **Send or log a text message** send for real with status `outbox` (from the user's connected mailbox, or one of your Close numbers); `draft` keeps one, and `sent` or `inbox` log one that went outside Close.
- Ids are text, such as `lead_...`, `cont_...`, `oppo_...`.

## Actions

- **List leads** (`list_leads`): Every lead (a company with its contacts), the last changed first; every page.
- **Look up a lead** (`get_lead`): One lead, by id, with its contacts, opportunities and tasks.
- **Add a lead** (`create_lead`): A new lead (a company), with its contacts and addresses if given.
- **Change a lead** (`update_lead`): Changes the fields given of a lead, such as its status; the others stay.
- **Delete a lead** (`delete_lead`): Removes a lead, with its contacts, activities, tasks and opportunities.
- **List contacts** (`list_contacts`): Every contact, or one lead's; every page.
- **Look up a contact** (`get_contact`): One contact, by id.
- **Add a contact** (`create_contact`): A new contact on a lead, with its emails and phones (with no lead given, a lead is made for it).
- **Change a contact** (`update_contact`): Changes the fields given of a contact; emails or phones given take the place of those there.
- **Delete a contact** (`delete_contact`): Removes a contact.
- **List opportunities** (`list_opportunities`): Opportunities (deals), all of them or a lead's, a user's or those of a status; every page.
- **Look up an opportunity** (`get_opportunity`): One opportunity (deal), by id.
- **Add an opportunity** (`create_opportunity`): A new opportunity (deal) on a lead, with its status, value and chance of winning.
- **Change an opportunity** (`update_opportunity`): Changes the fields given of an opportunity, such as its status or value.
- **List tasks** (`list_tasks`): Tasks, all of them or a lead's, a user's, the open or the done; every page.
- **Add a task** (`create_task`): A task on a lead, for a user, on a day or at a time.
- **Change a task** (`update_task`): Changes the fields given of a task, or marks it done.
- **List notes** (`list_notes`): Notes, all of them or a lead's, the newest first; every page.
- **Add a note** (`create_note`): A note on a lead.
- **Log a call** (`log_call`): Records a call made or taken outside Close, on a lead.
- **Send or log an email** (`create_email`): An email on a lead: sent now from the user's connected mailbox (status outbox), kept as a draft, or one sent or received elsewhere logged.
- **Send or log a text message** (`create_sms`): A text message on a lead: sent now from one of your Close numbers (status outbox), kept as a draft, or one sent or received elsewhere logged.
- **List lead statuses** (`list_lead_statuses`): The statuses a lead can have, with their ids.
- **List opportunity statuses** (`list_opportunity_statuses`): The statuses an opportunity can have (active, won, lost), with their ids and pipelines.
- **List users** (`list_users`): The organization's users, with their ids.

## Triggers

- **A lead added or changed** (`updated_lead`): Each lead added or changed, the last changed asked for every few minutes (Close lists them so).
- **A new opportunity** (`new_opportunity`): Each opportunity (deal) added, the newest asked for every few minutes.
- **A new task** (`new_task`): Each task added (one made by hand, or an email or call to answer), the newest asked for every few minutes.

Each asks Close every 5 minutes, the newest (or last changed) first, and runs the records not seen before (or changed since); the first poll runs nothing.

## Not done

- Webhooks: Close signs its deliveries with a key that is given in hex and used as bytes, which a trigger here cannot yet check (an engine change: a signing secret read as hex); the triggers ask Close's lists instead.
- Lists in the query sent once for each value (notes of several leads at once).
- Custom fields, smart views and the advanced filter, sequences, bulk actions, reports, meetings, files, pipelines and statuses changed.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference. Most answers are made from the API description's schemas.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Close documents it.

```sh
openduct app check apps/close --bar 80
openduct app test apps/close
```
