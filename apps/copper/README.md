# Copper

People, leads, companies, opportunities, tasks and notes in [Copper](https://www.copper.com): records found, added and changed, leads and deals moved along, notes and tasks added.

Written by hand from Copper's Developer API reference, <https://developer.copper.com> (read on 2026-11-28): Copper publishes no API description file, and the reference names no licence, so every label and description here is in our own words.

## Signing in

- **Your email and an API key** (`copper`): in Copper, **System settings → API Keys → Generate API key**. Give the key and the email of the person who made it; both go in headers on every request, as Copper asks.

## Good to know

- Lists are Copper's searches: with nothing given they list everything, 200 a page, every page (Copper gives at most the first 100,000 of a search).
- A task's due time is given as a time such as `2026-12-01T09:00:00Z` and sent in seconds since 1970, as Copper keeps it. An opportunity's close date is text, `MM/DD/YYYY`.
- A change sends only the fields given; to change a person's company, Copper asks for its related-items calls (not done here).
- **Add a note** logs a note; with an activity type's id (a phone call's or a meeting's, which differ by account) it logs that instead.

## Actions

- **List people** (`list_people`): People, all of them or those that fit what is given (a name, emails, tags, a company); every page.
- **Look up a person** (`get_person`): One person, by id.
- **Find a person by email** (`find_person_by_email`): The person with this email (no two people share one).
- **Add a person** (`create_person`): A new person, with the email, phone, title, company and tags given.
- **Change a person** (`update_person`): Changes the fields given of a person; the others stay. An email or phone given takes the place of those there.
- **Delete a person** (`delete_person`): Removes a person for good.
- **List leads** (`list_leads`): Leads, all of them or those that fit what is given (a name, an email, tags); every page.
- **Look up a lead** (`get_lead`): One lead, by id.
- **Add a lead** (`create_lead`): A new lead, with the email, phone, company, value and tags given.
- **Change a lead** (`update_lead`): Changes the fields given of a lead, such as its status; the others stay.
- **Delete a lead** (`delete_lead`): Removes a lead for good.
- **List companies** (`list_companies`): Companies, all of them or those that fit what is given (a name, an email domain, tags); every page.
- **Look up a company** (`get_company`): One company, by id.
- **Add a company** (`create_company`): A new company, with the email domain, phone, address and tags given (no two companies share an email domain).
- **Change a company** (`update_company`): Changes the fields given of a company; the others stay.
- **List opportunities** (`list_opportunities`): Opportunities (deals), all of them or those of a pipeline, stage, company or owner; every page.
- **Look up an opportunity** (`get_opportunity`): One opportunity (deal), by id.
- **Add an opportunity** (`create_opportunity`): A new opportunity (deal), for a person, in a pipeline and stage if given.
- **Change an opportunity** (`update_opportunity`): Changes the fields given of an opportunity, such as its stage, status or value; the others stay.
- **List pipelines** (`list_pipelines`): The account's pipelines, each with its stages and their ids.
- **List users** (`list_users`): The account's users, with their ids (an owner is one of them).
- **List tasks** (`list_tasks`): Tasks, all of them or those of an owner, a status or an opportunity; every page.
- **Add a task** (`create_task`): A new task, due at a time, on a person, lead, company, opportunity or project if given.
- **Change a task** (`update_task`): Changes the fields given of a task, or marks it done (status Completed); the others stay.
- **Add a note** (`add_note`): A note on a person, lead, company or opportunity - or, with an activity type's id, a call or meeting logged.

## Triggers

- **A new person** (`new_person`): Each person added to Copper, as Copper says so: turning the workflow on subscribes its address, turning it off ends the subscription. A run gets the record's id; Look up a person reads the rest.
- **A new lead** (`new_lead`): Each lead added to Copper, as Copper says so: turning the workflow on subscribes its address, turning it off ends the subscription. A run gets the record's id; Look up a lead reads the rest.
- **A new opportunity** (`new_opportunity`): Each opportunity (deal) added to Copper, as Copper says so: turning the workflow on subscribes its address, turning it off ends the subscription. A run gets the record's id; Look up an opportunity reads the rest.
- **An opportunity changed** (`updated_opportunity`): Each change of an opportunity (its stage, status, value or any other field), as Copper says so: turning the workflow on subscribes its address, turning it off ends the subscription. A run gets the record's id; Look up an opportunity reads the rest.

Copper sends a record's id, not the record: a delivery of several ids starts a run for each. Copper sends each once and never again, so a delivery missed while the studio is down is lost.

## Not done

- Signing in at Copper (OAuth 2.0): Copper offers it to partner apps; this app takes a key.
- Projects, related items, bulk creates and updates, converting a lead, custom field definitions, activity types and searching activities.
- Copper puts no signature on what it sends: a trigger's deliveries carry a token of the workflow's own in a header (Copper sends the headers a subscription names), and one without it is refused.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Copper documents it.

```sh
openduct app check apps/copper --bar 80
openduct app test apps/copper
```
