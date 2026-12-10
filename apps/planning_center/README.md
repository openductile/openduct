# Planning Center

Services and Giving in [Planning Center](https://www.planningcenter.com), the software churches plan services and
take gifts with: service types, upcoming plans and who is scheduled on which team and position, people's email
addresses, donations and the people who gave them - with each new donation as it comes.

## Source

Written by hand from the Planning Center API documentation, <https://api.planningcenteronline.com/docs>, read on
2026-12-04: the guides Authentication, JSON-API, Dates & Times, Errors, Rate Limiting and Webhooks, and the reference
for Services (version 2018-11-01: ServiceType, Plan, PlanPerson, Person, Email) and Giving (version 2019-10-18:
Donation, Person). Labels and descriptions are our own words.

## Signing in

- **A personal access token** (`planning_center`): made at <https://api.planningcenteronline.com/personal_access_tokens>
  by the person whose access the workflows should have; its application ID and secret are sent as HTTP Basic. Planning
  Center allows these for a church's own use only.
- **Sign in with Planning Center** (`planning_center_oauth`): OAuth 2.0 with the scopes `services`, `giving` and
  `people`. Whoever adds the credential registers an OAuth application at
  <https://api.planningcenteronline.com/oauth/applications> (only organization administrators can make one) with the
  callback address shown in the credential's form, and types its client ID and secret into the credential.

Every request is made as that person: what they cannot see in Planning Center, the API does not show either. Planning
Center allows 100 requests in 20 seconds a person.

## Actions

- **List service types** (`list_service_types`): their ids and names.
- **Find plans** (`list_plans`): a service type's next plans (or its latest past ones), with title, series, dates and
  the first service's time.
- **List who is scheduled** (`list_team_members`): everyone on a plan with their team's name, position and status
  (`C` confirmed, `U` unconfirmed, `D` declined, left out unless asked).
- **Get a person** (`get_person`): a Services person's name and email addresses, the primary one as `email`.
- **Find donations** (`list_donations`): received on or after a day, by method; amounts in cents; up to 500.
- **Get a giver** (`get_giver`): a Giving person's name, email addresses (the primary as `email`), donor number and
  when they first gave.

## Triggers

- **A new donation** (`new_donation`): each donation recorded since the last look, asked for every five minutes.
  Planning Center also sends webhooks, signed with HMAC-SHA256, but the names of the events it sends are listed only
  to a signed-in user, so they are not used here.

## Not done

People (adding and changing people, lists, workflows), Check-Ins, Groups, Calendar, Registrations, scheduling people
into plans, songs and items, and recording donations or batches.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action (one with the OAuth
sign-in), a refusal in Planning Center's words and a poll for new donations.

```sh
openduct app check apps/planning_center --bar 80
openduct app test apps/planning_center
```
