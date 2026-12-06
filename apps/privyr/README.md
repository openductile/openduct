# Privyr

New leads sent into [Privyr](https://www.privyr.com), the mobile CRM for salespeople: the lead appears in the
salesperson's client list at once, with an alert on the phone, ready to be called or messaged.

## Source

Written by hand from Privyr's webhook API documentation, "Privyr Webhook For Integrations"
(<https://documenter.getpostman.com/view/7718817/2s93RXsW9Z>, read 2026-12-04), and its help page "Connecting to
Custom Lead Sources via Webhooks" (<https://help.privyr.com/?p=3633>): each account's own incoming-leads address, a
POST of `name` (required), `email`, `phone`, `display_name` and `other_fields`, answered `{success, lead_id}`. Labels
and descriptions are our own words.

## Signing in

**The account's lead address**: in the Privyr app or website, **Account** → **Integrations** → **Webhooks** (or the
lead source you connect): copy the webhook address, `https://www.privyr.com/api/v1/incoming-leads/.../...`. It is
the account's own and works as its key: keep it secret.

## Actions

- **Send a lead to Privyr** (`create_lead`): name, phone (with its country code), email, the name the lead sees on
  what is sent to them, and any other details as label and value (`{Source: Website form, Budget: 400k}`), shown on
  the lead in Privyr. Gives Privyr's `lead_id`.

## Not done

- Reading leads back, and any trigger: Privyr's public API takes leads in; it sends nothing out.
- Adding activities to a lead's timeline (`timeline-items`): its documentation gives the lead's id as a number while
  a lead's id is text, and says no more of the token it needs.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a lead sent with its source and
budget, and an address no longer valid.

```sh
openduct app check apps/privyr --bar 80
openduct app test apps/privyr
```
