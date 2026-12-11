# Patreon

A creator's [Patreon](https://www.patreon.com): campaigns and their tiers, members with what they pay and which
tier they are in, and a run for each new member, pledge started, changed or ended, or post published.

## Source

Written by hand from Patreon's API documentation (<https://docs.patreon.com>, read 2026-12-04): APIv2's OAuth and
scopes, the creator's access token, `GET /api/oauth2/v2/campaigns`, `/campaigns/{id}/members` and `/members/{id}`
(each field asked for by name, cursor pages), and the Webhooks API (`POST` and `DELETE /api/oauth2/v2/webhooks`, the
`X-Patreon-Event` header). Labels and descriptions are our own words.

## Signing in

- **Sign in with Patreon** (OAuth): register a client at <https://www.patreon.com/portal/registration/register-clients>
  (API version 2) with the callback address shown in the credential's form as a redirect URI, and type its client id
  and secret into the credential. Scopes asked: `identity`, `campaigns`, `campaigns.members`,
  `campaigns.members[email]` and `w:campaigns.webhook`.
- **The creator's access token**: for your own campaign, the Creator's Access Token shown on the same page for your
  client. It has every scope. Patreon lets it run out: refresh it there when it does.

## Actions

- **List your campaigns** (`list_campaigns`): name, patron count, address, and each tier's id, title and price (in
  cents).
- **List a campaign's members** (`list_members`): every member, paying or free - name, email (when the member shares
  it), `patron_status` (`active_patron`, `declined_patron`, `former_patron` or none), what they pay now, what they
  have paid in all, last and next charge, and their tiers - every page.
- **Get a member** (`get_member`): one member by their member id (not their user id), with the same details.

## Triggers

- **A member or post event** (`member_event`): `members:create`, `members:update`, `members:delete`,
  `members:pledge:create`, `members:pledge:update`, `members:pledge:delete`, `posts:publish`, `posts:update` or
  `posts:delete` - named in `events`, separated by commas, no spaces. Turning the workflow on registers its address
  with Patreon for the campaign; turning it off removes it. A run gets `{event, id, type, attributes,
  relationships}`: for a member, read it again with **Get a member** for its tiers and email. Patreon signs each
  delivery with HMAC-MD5, which OpenDuct does not check: the address registered carries a token of the workflow's own
  (`?token=`), and a delivery without it is refused.

## Not done

- Posts, lives, benefits, deliverables and addresses; changing or pausing a webhook.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a campaign with its tiers, members
over two pages, a member read back, a token without the members scope, the webhook registered and removed, a new pledge
delivered and an event not asked for.

```sh
openduct app check apps/patreon --bar 80
openduct app test apps/patreon
```
