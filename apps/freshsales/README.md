# Freshsales

Contacts, accounts, deals, notes and tasks in [Freshsales](https://www.freshworks.com/crm/sales/) (Freshworks CRM): records found, added and changed, deals moved along, notes and tasks added.

Written by hand from the Freshsales API reference, <https://developers.freshworks.com/crm/api/> (read on 2026-11-28): Freshworks publishes no API description file for it, and the reference names no licence, so every label and description here is in our own words.

## Signing in

- **Your account's name and API key** (`freshsales`): in Freshsales, your picture → **Profile Settings → API Settings**: the API key, and under it the bundle alias (`mycompany.myfreshworks.com/crm/sales`). Give the alias's first part (`mycompany`) as the account's name. The key is sent as `Authorization: Token token=...`.

An account whose alias is not on `myfreshworks.com` (an older `freshsales.io` address) is not reached by this app.

## Good to know

- Freshsales lists records by *view*: **List contact views** (and the accounts' and deals') give the views' ids, and a list or a trigger names one - All Contacts for every contact.
- A list reads every page, 25 records a page; a view gives each record in short. **Look up a contact** reads the whole of one.
- Custom fields go by their names (`cf_...`) in `custom_field`.
- Choices such as a deal's stage, a source or an owner are ids: **List deal stages** and **List users** give them, as Freshsales answers (the reference shows no example of these two answers, so they are passed on whole).

## Actions

- **List contact views** (`list_contact_views`): The views of contacts (All Contacts, New Contacts, your own), with their ids: List contacts asks for one.
- **List contacts** (`list_contacts`): The contacts of a view, sorted if asked; every page.
- **Look up a contact** (`get_contact`): One contact, by id, with its accounts or owner if asked.
- **Find by a field's exact value** (`find`): Contacts, accounts or deals whose field (an email, a name, a phone) is exactly this.
- **Search** (`search`): Contacts, accounts, deals or users whose name or email holds a word; each result says its type.
- **Add a contact** (`create_contact`): A new contact: Freshsales asks for an email, a mobile number or a Twitter name.
- **Change a contact** (`update_contact`): Changes the fields given of a contact; the others stay.
- **Add or change a contact by email** (`upsert_contact`): Changes the contact with this email, or adds one when there is none.
- **Delete a contact** (`delete_contact`): Removes a contact.
- **List account views** (`list_account_views`): The views of accounts, with their ids: List accounts asks for one.
- **List accounts** (`list_accounts`): The accounts (companies) of a view, sorted if asked; every page.
- **Look up an account** (`get_account`): One account (company), by id, with its owner if asked.
- **Add an account** (`create_account`): A new account (company), with its website, phone and address as given.
- **Change an account** (`update_account`): Changes the fields given of an account; the others stay.
- **List deal views** (`list_deal_views`): The views of deals (Open Deals, Won Deals, your own), with their ids: List deals asks for one.
- **List deals** (`list_deals`): The deals of a view, sorted if asked; every page.
- **Look up a deal** (`get_deal`): One deal, by id, with its owner if asked.
- **Add a deal** (`create_deal`): A new deal for an account, with its value, stage and expected close as given.
- **Change a deal** (`update_deal`): Changes the fields given of a deal, such as its stage or value; the others stay.
- **Add a note** (`add_note`): A note on a contact, an account or a deal.
- **List tasks** (`list_tasks`): Tasks of one kind: open, due today, due tomorrow, overdue or completed; every page.
- **Add a task** (`create_task`): A new task for a user, due at a time, on a contact, an account or a deal.
- **Change a task** (`update_task`): Changes the fields given of a task, or marks it done (status 1); the others stay.
- **List users** (`list_owners`): The account's users, with their ids (an owner is one of them), as Freshsales gives them.
- **List deal stages** (`list_deal_stages`): The deal stages, with their ids, as Freshsales gives them.

## Triggers

- **A new contact** (`new_contact`): Each contact added to a view (All Contacts for every one), the newest asked for every few minutes.
- **A new account** (`new_account`): Each account added to a view (All Accounts for every one), the newest asked for every few minutes.
- **A new deal** (`new_deal`): Each deal added to a view (Open Deals, Won Deals, or all of them), the newest asked for every few minutes.
- **A deal added or changed** (`updated_deal`): Each deal of a view added or changed (its stage, its value), the last changed asked for every few minutes.

Each asks its view every 5 minutes, sorted so the newest (or last changed) come first, and runs those not seen before (or changed since); the first poll runs nothing.

## Not done

- Webhooks: Freshsales sends them from its own workflows (set up in its pages), with no signature this app can check; the triggers here ask the views instead.
- Appointments, sales activities, phone calls, marketing lists, products, documents, custom modules, bulk changes, cloning and forgetting records.
- Accounts on a `freshsales.io` address.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Freshsales documents it.

```sh
openduct app check apps/freshsales --bar 80
openduct app test apps/freshsales
```
