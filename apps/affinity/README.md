# Affinity

Companies, people, opportunities, lists, notes and reminders in [Affinity](https://www.affinity.co): records found and added, put on lists, notes and reminders added.

Made by `openduct app from-openapi` from Affinity's API description (API v2, version 2026-09-17), <https://developer.affinity.co/api-reference/openapi.json>, fetched on 2026-11-28, then finished by hand. The description's licence is proprietary (Affinity's terms of use, <https://www.affinity.co/legal/terms-of-use>), so every label and description here is in our own words. The vendor's API reference: <https://developer.affinity.co/>.

## Signing in

- **An API key** (`affinity`): in Affinity, **Settings → Manage Apps** (you need the permission to generate an API key); it is sent as `Authorization: Bearer`.
- **Sign in with Affinity** (`affinity_oauth`): a sign-in at Affinity (OAuth 2.0, scopes `api` and `offline_access`). Once for the installation, its admin registers an OAuth app with Affinity as its reference's *OAuth Apps* page says (<https://developer.affinity.co/pages/external-api-v2/oauth-apps>), gives it the callback address shown under **Settings → App sign-ins**, and enters the client id and secret there. Each workspace then connects its own Affinity account under Credentials.

## Good to know

- A list is a pipeline or any other list of companies, people or opportunities; a row of it (a list entry) holds the record and the list's own fields. An opportunity's stage and value are such fields.
- Affinity marks several of these calls as beta (searching companies and people, adding and changing a person, adding and renaming an opportunity, adding to a list): they may change.
- Companies are read, not added: this version of the API has no call that adds or changes one.

## Actions

- **List companies** (`list_companies`): Every company, with its fields that belong to no list; every page.
- **Look up a company** (`get_company`): One company, by id.
- **Search companies** (`search_companies`): Companies whose name or domain holds a word (three letters or more), or that fit a filter; up to 100.
- **List people** (`list_people`): Every person, with the fields that belong to no list; every page.
- **Look up a person** (`get_person`): One person, by id.
- **Search people** (`search_people`): People whose name or email holds a word (three letters or more), or who fit a filter; up to 100.
- **Add a person** (`create_person`): A new person, with a name and email addresses.
- **Change a person** (`update_person`): Changes the name, emails or fields given of a person.
- **List opportunities** (`list_opportunities`): Every opportunity (deal), by name and list; every page.
- **Look up an opportunity** (`get_opportunity`): One opportunity, by id: its name and list (its values are fields of its list entry).
- **Add an opportunity** (`create_opportunity`): A new opportunity (deal) on an opportunity list.
- **Rename an opportunity** (`update_opportunity`): Changes an opportunity's name (its other values are fields of its list).
- **List lists** (`list_lists`): The account's lists (pipelines and other lists of companies, people or opportunities), with their ids; every page.
- **Look up a list** (`get_list`): One list, by id.
- **List the rows of a list** (`list_list_entries`): Every row of a list - each a company, person or opportunity with the list's fields; every page.
- **Add to a list** (`add_to_list`): Puts a company or a person on a list, as a new row.
- **List notes** (`list_notes`): Every note but replies, or those a filter keeps; every page.
- **Look up a note** (`get_note`): One note, by id.
- **Add a note** (`create_note`): A note on people, companies or opportunities; its text is HTML.
- **Change a note** (`update_note`): Changes a note's text, or the people, companies and opportunities it is on.
- **Search notes** (`search_notes`): Notes that fit a few words, the best first - all notes, or a company's.
- **List a company's notes** (`list_company_notes`): The notes on a company and on its people; every page.
- **List a person's notes** (`list_person_notes`): The notes on a person, on meetings the person was at, and those that mention the person; every page.
- **List reminders** (`list_reminders`): The reminders you may see, or those a filter keeps; every page.
- **Add a reminder** (`create_reminder`): A reminder for a user, due at a time, on a company, a person or an opportunity.

## Triggers

- **A new row on a list** (`new_list_entry`): Each company, person or opportunity put on a list (a new deal in a pipeline), asked for every few minutes.

The trigger reads the whole list every 5 minutes (Affinity names no order for it) and runs the rows not seen before; the first poll runs nothing. A list of more than 5,000 rows is too long for it.

## Not done

- Field values: reading and changing the fields of a company, a person or a list entry (an opportunity's stage), and the fields' own settings.
- Lists in the query sent once for each value (`ids`, `fieldIds`, `fieldTypes`, `includes`): a list reads every record with the fields that belong to no list.
- More pages of a search: a search gives up to 100.
- Webhooks: Affinity can call an address (beta), but its description names no signature to check a delivery by; the trigger asks the list instead.
- Recurring reminders, replies and interaction notes, files, transcripts, meetings, calls, emails, chat messages, merges, teams and users.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference. Answers are made from the API description's schemas.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Affinity documents it.

```sh
openduct app check apps/affinity --bar 80
openduct app test apps/affinity
```
