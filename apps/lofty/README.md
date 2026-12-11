# Lofty

Leads in [Lofty](https://lofty.com), the real estate CRM: found, added, updated and noted; their property alerts and
market snapshots set up, so Lofty emails each lead the listings or the homes sold around them; and an event as each
lead is added or changed.

## Source

Written by hand from Lofty's developer documentation, <https://developer.lofty.com>, read on 2026-12-04: API keys and
OAuth 2.0, error codes (`X-Error-Status`, `{code, message}`), Leads (list, get, create, update), Notes, Saved Searches
(list, create) and Webhooks (subscribe with a custom authentication header, delete, the Lead Info payload). Labels and
descriptions are our own words.

## Signing in

- **An API key** (`lofty`): in Lofty, **Settings → Integrations → API**, create a key with the permissions the
  workflow needs (Leads, Notes, Saved Searches, Webhooks). It acts as the user who made it, and sees the leads that user
  can see. Lofty may restrict a key that is used from many changing addresses.
- **Sign in with Lofty** (`lofty_oauth`): whoever adds the credential registers an app in Lofty's Developer Portal
  (<https://api.lofty.com/vendor/frontend/static/index.html#/login>) with the callback address shown in the
  credential's form as its redirect URI and the permissions the workflows need, and types its client ID and secret
  into the credential. New apps start in Lofty's development mode.

Every request asks Lofty to answer a refusal with an error status (`X-Error-Status: true`); a refusal says Lofty's
own message.

## Actions

- **Find leads** (`list_leads`): by words in the name, phone or email, an exact email address, any or all of some
  tags, stage, source, segments, the agent assigned, or when they were added; up to 1,000. Whether each lead may be
  emailed, called or texted is read too.
- **Get a lead** (`get_lead`), **Add a lead** (`create_lead`: routed by Lofty's rules unless an agent is named, with
  the cities and price range they are looking in) and **Update a lead** (`update_lead`: stage, tags added, source,
  name, emails, phones, agent).
- **Add a note to a lead** (`add_note`).
- **List a lead's property alerts and market snapshots** (`list_saved_searches`) and **Set up a property alert or
  market snapshot** (`create_saved_search`): Lofty then emails the lead itself, as often as asked.

## Triggers

- **A lead added or changed** (`lead_event`): each lead Lofty reports created, updated or deleted (created only, unless
  the workflow names others), with its id, what happened and when; read the lead with **Get a lead**. Turning the
  workflow on subscribes it to Lofty's Lead Info events (`POST /v1.0/webhook`, list 2) with an `X-OpenDuct-Token`
  header carrying a secret of the workflow's own, which each delivery is checked against; turning it off deletes the
  subscription. By default Lofty sends the leads assigned to the key's user (and all, for a company owner or admin);
  **every lead the user manages** asks for its ownership-based delivery. Lofty also signs deliveries in its own way
  (Standard Webhooks); that signature is not checked here, the header is.

## Not done

Listings (their search answers in a shape the reference does not set out), transactions, tasks and appointments,
calls, texts and emails, showings, lead routing, and the other webhook events.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, two pages of leads,
two refusals in Lofty's words, a delivery of two new leads, a forged one, and turning the trigger on and off.

```sh
openduct app check apps/lofty --bar 80
openduct app test apps/lofty
```
