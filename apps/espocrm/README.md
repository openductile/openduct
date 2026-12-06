# EspoCRM

Leads in [EspoCRM](https://www.espocrm.com), the open-source CRM, on your own server or EspoCRM's cloud: added,
found by email address and updated.

## Source

Written by hand from EspoCRM's API documentation, <https://docs.espocrm.com/development/api/> and its pages on CRUD
and search parameters, read on 2026-12-04, and the Lead entity as EspoCRM defines it
(`application/Espo/Modules/Crm/Resources/metadata/entityDefs/Lead.json`). Labels and descriptions are our own words.

## Signing in

- **Your EspoCRM's address and an API user's key** (`espocrm`): in Administration → API Users, make an API user with
  the authentication method *API Key* and a role that may read, create and edit leads; its key is sent as
  `X-Api-Key`.

## Actions

- **Add a lead** (`create_lead`): its name, company, email address, phone number, title, website, where it came from
  (`source`: Call, Email, Existing Customer, Partner, Public Relations, Web Site, Campaign, Other) and its campaign,
  what it wrote, its status, and the user it is assigned to. EspoCRM refuses one that looks like a lead it already
  has, with 409 and the duplicates.
- **Find leads by email address** (`find_leads`): the newest first, as `searchParams` with an `equals` condition.
- **Change a lead** (`update_lead`): its status, the user it is assigned to, or its note.

## Not done

Contacts, accounts, opportunities, converting a lead, the stream, HMAC sign-in, and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action and two refusals, with made-up data.
