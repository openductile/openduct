# Apollo

People and companies found in [Apollo](https://www.apollo.io)'s database, and your own contacts, accounts, deals, tasks and sequences in Apollo: found, added, changed, and contacts put in sequences.

Made by `openduct app from-openapi` from Apollo's API description, <https://docs.apollo.io/openapi/apollo-rest-api.json> (OpenAPI 3), fetched on 2026-11-28, then finished by hand. The description names no licence, so every label and description here is in our own words. The vendor's API reference: <https://docs.apollo.io/reference/apollo-api>.

## Signing in

- **An API key** (`apollo`): made in Apollo as <https://docs.apollo.io/docs/create-api-key> says; it is sent in the `x-api-key` header. Which actions a key may use depends on your Apollo plan and on the key's own settings: Apollo answers 403 for one it may not.

## Good to know

- Apollo keeps two things apart: its *database* of people and companies (**Search people**, **Search companies**, **Find a person's details**, **Find a company's details**), and *your* contacts, accounts and deals.
- Finding details uses your plan's credits; searching people does not give emails or phones - finding a person's details does.
- A list of your records reads up to 10 pages of 100.
- A filter that takes several values in Apollo (titles, places, stages) takes one here.
- Adding a contact to a sequence needs the id of the mailbox it sends from: **List mailboxes** gives it.

## Actions

- **Find a person's details** (`find_person`): A person's details from Apollo's database - title, company, email - by an email, a LinkedIn address, or a name with a company. It uses credits of your plan.
- **Find a company's details** (`find_company`): A company's details from Apollo's database - industry, size, revenue, address - by its domain. It uses credits of your plan.
- **Search people in Apollo's database** (`search_people`): People in Apollo's database who fit what is given (a title, a place, a company): one page. It finds people; their emails and phones come from Find a person's details.
- **Search companies in Apollo's database** (`search_companies`): Companies in Apollo's database that fit what is given (a name, a place, a size, a keyword): one page.
- **List contacts** (`list_contacts`): Your contacts, all of them or those that fit words or a stage, sorted if asked; up to 1,000.
- **Look up a contact** (`get_contact`): One of your contacts, by id.
- **Add a contact** (`create_contact`): A new contact of yours, with its company, title, email and phones as given.
- **Change a contact** (`update_contact`): Changes the fields given of a contact; the others stay.
- **List accounts** (`list_accounts`): Your accounts (companies), all of them or those of a name or a stage, sorted if asked; up to 1,000.
- **Look up an account** (`get_account`): One of your accounts (companies), by id.
- **Add an account** (`create_account`): A new account (company) of yours.
- **Change an account** (`update_account`): Changes the fields given of an account; the others stay.
- **List deals** (`list_deals`): Deals, all of them or those of a name, a stage or an account, the newest first unless asked; up to 1,000.
- **Look up a deal** (`get_deal`): One deal, by id.
- **Add a deal** (`create_deal`): A new deal, for an account, with its amount, stage and close date as given.
- **Change a deal** (`update_deal`): Changes the fields given of a deal, such as its stage or amount.
- **List tasks** (`list_tasks`): Your team's tasks, sorted if asked; up to 1,000.
- **Add a task** (`create_task`): A task for a user about a contact: a call, an email or another action, due at a time.
- **Complete a task** (`complete_task`): Marks a task done, with a note if given.
- **List sequences** (`list_sequences`): Your sequences, all of them or those of a name, with their ids; up to 1,000.
- **Add a contact to a sequence** (`add_contact_to_sequence`): Puts a contact in a sequence, its emails sent from one of your mailboxes (see List mailboxes).
- **List mailboxes** (`list_email_accounts`): The mailboxes connected to Apollo, with their ids: a sequence sends from one.
- **List users** (`list_users`): Your team's users, with their ids (an owner is one of them); every page.
- **List contact stages** (`list_contact_stages`): The stages a contact can be at, with their ids.
- **List deal stages** (`list_deal_stages`): The stages a deal can be at, with their ids.

## Triggers

- **A new contact** (`new_contact`): Each contact added to your Apollo, the newest asked for every few minutes.
- **A new account** (`new_account`): Each account (company) added to your Apollo, the newest asked for every few minutes.
- **A new deal** (`new_deal`): Each deal added, the newest asked for every few minutes.

Each asks Apollo every 5 minutes, the newest first, and runs the records not seen before; the first poll runs nothing.

## Not done

- Signing in at Apollo (OAuth 2.0): Apollo keeps it for its partners; this app takes an API key.
- Lists in the query sent once for each value: several titles, places or stages in one search, several contacts added to a sequence at once.
- Phone numbers found (Apollo sends them later to an address of yours), bulk calls, calls and conversations, emails drafted and sent, lists, custom fields, notes, reports.
- Webhooks: Apollo has none for new records; the triggers ask its searches.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference. Most answers are made from the API description's schemas.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Apollo documents it.

```sh
openduct app check apps/apollo --bar 80
openduct app test apps/apollo
```
