# Clio

Contacts, matters, tasks and time entries in [Clio Manage](https://www.clio.com), the practice management software for law firms.

## Source

Written by hand from Clio's API v4 reference (its OpenAPI description) and its guides on authorization, fields,
paging, regions, contacts and matters, <https://docs.developers.clio.com>, read on 2026-12-04. Labels and
descriptions are our own words.

## Signing in

- **Sign in with Clio** (`clio`). Whoever adds the credential makes an app in Clio's developer portal, with the
  callback address shown in the credential's form as its redirect URL and these permissions: Contacts, Matters and
  Tasks (read and write), Users (read), and Activities (read) for time entries, and types its key and secret into the
  credential. Clio's permissions are set on the app, not asked for at sign-in. Once signed in, the user's id is read
  (`who_am_i`): tasks go to that user when no one else is named.
- Clio's **US region** (app.clio.com). Its EU, Canadian and Australian regions are separate services, each with its
  own developer portal; they are not covered here.

## Actions

- **Find contacts** (`find_contacts`): people and companies whose name, email address, phone number or address holds
  the words given; up to 1,000.
- **Add a contact** (`create_contact`): a person by first and last name (Clio's preferred way), or a company by name,
  with an email address and a phone number when given.
- **Find matters** (`find_matters`): by words in the number or description, or a client's matters, by status.
- **Find time and expense entries** (`find_activities`): unbilled, billed, draft or non-billable; time entries,
  expenses or fixed fees; one lawyer's or one matter's; dated between two days - each with its hours, rate, total,
  note, matter and who recorded it (with their email); up to 1,000 (added 2026-12-04, from the same reference).
- **Open a matter** (`create_matter`): for a client, with its description, practice area, responsible attorney, the
  date it opened and a reference of your own. A number given is used only when the firm numbers matters by hand;
  with Clio's automatic numbering it gives the next one itself.
- **Add a task** (`create_task`) and **Look up a task** (`get_task`): a task for a user, on a matter, with when it is
  due and its priority (the user is told); and later its status and when it was done.

## Not done

Documents (their upload is a three-step exchange with a storage address), bills, time entries, calendars, custom
fields, webhooks, and the EU, Canadian and Australian regions.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, a refusal, and two pages of contacts, with made-up
data.
