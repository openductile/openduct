# AgencyZoom

Leads in [AgencyZoom](https://agencyzoom.com), the sales and service software insurance agencies run on: found by
name, email, phone, status, pipeline or stage, read in full, added to the right pipeline and stage with a producer and
a lead source, and noted - with the agency's pipelines, employees and lead sources listed for the ids those ask for.

## Source

Written by hand from AgencyZoom's OpenAPI reference, <https://app.agencyzoom.com/openapi/agencyzoom.yaml> (shown at
<https://app.agencyzoom.com/openapi/>), read on 2026-12-04: Log the user in, Search leads, Get the lead details, Create
lead, Create a lead note, Get a list of pipelines and stages, Get a list of employees, Get a list of lead sources and
the error model. Labels and descriptions are our own words.

## Signing in

**An AgencyZoom user's email and password** (`agencyzoom`): AgencyZoom's API signs in as a user and gives a token for
that user's own rights, so use the agency owner's login (or a user made for the purpose) to reach every lead. Each
action signs in, then makes its request: two calls of AgencyZoom's 120 a minute. AgencyZoom's plan pages do not say
which plans include the API: ask AgencyZoom if a sign-in is refused.

## Actions

- **Find leads** (`list_leads`): a page of up to 100 leads by the start of their name, email or phone, status (0 new,
  1 quoted, 2 won, 3 lost, 4 contacted), pipeline, stage, producer, lead source or the days they were made; `page`
  asks for the next 100.
- **Get a lead** (`get_lead`): contact details, address, status, dates, quoted and sold premium (in cents), producer,
  service rep, pipeline and stage.
- **Add a lead** (`create_lead`): a personal lead in a pipeline and stage, assigned to a producer, from a lead source;
  AgencyZoom requires all four, a first name, an email and a country. Gives the new lead's id.
- **Add a note to a lead** (`add_note`).
- **List pipelines, producers or lead sources** (`list_setup`): `pipelines` (lead pipelines with their stages),
  `employees` (with who is a producer and who is active) or `lead_sources`.

## Triggers

None: AgencyZoom sends no webhooks, and its sign-in (a token for each request's email and password) does not fit a
polling trigger. Start workflows from the form, website or app the leads come from.

## Not done

Moving leads between stages and statuses (the reference does not make clear which fields it reads), business leads,
quotes, opportunities, customers, policies, tasks, text threads and files.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action after signing in, a
second page of leads, employees listed, a wrong password and a refused field.

```sh
openduct app check apps/agencyzoom --bar 80
openduct app test apps/agencyzoom
```
