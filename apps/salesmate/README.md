# Salesmate

Contacts, companies, deals, activities and notes in [Salesmate](https://www.salesmate.io): records found, added and changed, deals moved along, calls, tasks and notes added.

Written by hand from Salesmate's API reference, <https://apidocs.salesmate.io/> (its v4 calls, read on 2026-11-28): Salesmate publishes no API description file, and the reference names no licence, so every label and description here is in our own words.

## Signing in

- **Your account's name and an access key** (`salesmate`): an access key of your Salesmate account, from its settings. Give the account's name (`mycompany` of `mycompany.salesmate.io`) and the key; they go in the `accessToken` and `x-linkname` headers, as Salesmate asks.

## Good to know

- A list is Salesmate's search: with no rules it lists everything (by the rule its reference uses for that: created after 1970), 250 a page, every page. Rules are written as the reference writes them.
- A list gives the fields asked for; with none named, a usual set. **Look up a contact** reads the whole of one.
- Salesmate asks for an owner (a user's id) on every new record, and for a last name on a contact; a deal needs a main contact, a pipeline, a stage and a status too.
- Salesmate answers a failure with `Status: failure`, sometimes with status 200: the step fails in its words either way.
- The reference shows no example of the answer to adding or changing a record: the step gives what Salesmate answers in `Data`.

## Actions

- **List contacts** (`list_contacts`): Contacts: all of them, or those that fit the rules given, sorted if asked; every page.
- **Look up a contact** (`get_contact`): One contact, by id.
- **Add a contact** (`create_contact`): A new contact. Salesmate asks for an owner (a user's id: see List users).
- **Change a contact** (`update_contact`): Changes the fields given of a contact.
- **Delete a contact** (`delete_contact`): Removes a contact.
- **List companies** (`list_companies`): Companies: all of them, or those that fit the rules given, sorted if asked; every page.
- **Look up a company** (`get_company`): One company, by id.
- **Add a company** (`create_company`): A new company. Salesmate asks for an owner (a user's id: see List users).
- **Change a company** (`update_company`): Changes the fields given of a company.
- **Delete a company** (`delete_company`): Removes a company.
- **List deals** (`list_deals`): Deals: all of them, or those that fit the rules given, sorted if asked; every page.
- **Look up a deal** (`get_deal`): One deal, by id.
- **Add a deal** (`create_deal`): A new deal. Salesmate asks for an owner (a user's id: see List users).
- **Change a deal** (`update_deal`): Changes the fields given of a deal.
- **Delete a deal** (`delete_deal`): Removes a deal.
- **List activities** (`list_activities`): Activities: all of them, or those that fit the rules given, sorted if asked; every page.
- **Look up an activity** (`get_activity`): One activity, by id.
- **Add an activity** (`create_activity`): A new activity. Salesmate asks for an owner (a user's id: see List users).
- **Change an activity** (`update_activity`): Changes the fields given of an activity.
- **Add a note** (`add_note`): A note on a contact, a company, a deal or an activity; its text may be HTML.
- **List users** (`list_users`): The account's active users, with their ids (an owner is one of them).

## Triggers

- **A new contact** (`new_contact`): Each contact added, the newest asked for every few minutes.
- **A new company** (`new_company`): Each company added, the newest asked for every few minutes.
- **A new deal** (`new_deal`): Each deal added, the newest asked for every few minutes.

Each asks Salesmate's search every 5 minutes, the newest first, and runs the records not seen before; the first poll runs nothing.

## Not done

- Webhooks: Salesmate sends them from its own workflows (set up in its pages), with no signature this app can check; the triggers here ask its search instead.
- Products, custom modules, lookup fields, pinning, changing and reading notes, deleting an activity, and the v1 and v3 calls Salesmate has retired.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Salesmate documents it.

```sh
openduct app check apps/salesmate --bar 80
openduct app test apps/salesmate
```
