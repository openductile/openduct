# Follow Up Boss

People (leads, clients, past clients), notes, tasks, users and appointments in
[Follow Up Boss](https://www.followupboss.com), the CRM for real estate teams - new leads sent in the way Follow Up
Boss asks lead sources to, and each new person as they are added.

## Source

Written by hand from Follow Up Boss's API reference, <https://docs.followupboss.com>, read on 2026-12-04:
Registration and Identification, Authentication and Authorization, Error Responses, Pagination, Common Filters,
Rate Limiting, Webhooks, and the references for people, events, notes, tasks, users and appointments. Labels and
descriptions are our own words.

## Signing in

- **An API key** (`follow_up_boss`): a user's key, from **Admin → API** in Follow Up Boss, sent as the HTTP basic
  user name with no password. The key reaches what its user may: an agent's key only the people assigned to them, an
  owner's or a broker's the whole account.
- Follow Up Boss asks anyone using its API to **register their system** (free, at
  <https://apps.followupboss.com/system-registration>), and anyone serving a Follow Up Boss customer must. The
  system's name and key go in the credential's *X-System* and *X-System-Key*; they are sent on every request, and the
  name as the `system` of each lead sent in.

## Actions

- **Find people** (`find_people`) and **Look up a person** (`get_person`): newest first; by name, email address,
  phone, stage, lead source, tags, assigned agent, or those added or changed since a time; with all their fields
  (custom fields come as `custom...`, such as `customCloseDate`); up to 1,000.
- **Send in a lead** (`add_lead`): a registration, inquiry, seller inquiry, open house visit and the like, sent to
  `/events` - the one way Follow Up Boss asks lead sources to use, so it finds the person already there (by id,
  email address or phone) or adds them, and its lead routing, action plans and automations run. Its answer is the
  person.
- **Find a person's events** (`find_events`): what a person did as their lead sources sent it - inquiries, seller
  inquiries, saved searches, open house visits - with the property they asked about and the search they saved; of
  one or more kinds; up to 300.
- **Update a person** (`update_person`): stage, assigned agent, price, background, tags (added to theirs unless asked
  to replace them).
- **Add a note** (`add_note`) and **Add a task** (`create_task`): on a person's timeline; a task for an agent, due on a
  day or at a time.
- **List users** (`list_users`): agents, lenders and admins with their email address, phone and role.
- **Find appointments** (`find_appointments`): between two times, of a person or an agent, with who is invited.

## Triggers

- **A new person** (`new_person`): each person added - a lead from any source, or someone added by hand - asked for
  every five minutes, newest first; of one lead source (such as Zillow) when the workflow names it. Follow Up Boss
  sends webhooks too, but signs them over the Base64 of the body with the system key, which a trigger here cannot
  check, so they are not used.

## Not done

Webhooks, deals, pipelines, action plans, automations, text messages, calls, email marketing events, custom field
set-up, and OAuth sign-in (Follow Up Boss issues OAuth clients to its partners).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action, a refusal, two pages of people and a poll of new
people, with made-up data.
