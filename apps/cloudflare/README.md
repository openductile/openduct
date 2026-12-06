# Cloudflare

Your [Cloudflare](https://www.cloudflare.com) sites: their zones, the certificates that cover them and when each runs
out, the domains registered with Cloudflare and when they expire, addresses blocked or challenged, and their cache
cleared.

## Source

Written by hand from the Cloudflare API's description, <https://github.com/cloudflare/api-schemas> (`openapi.json`,
version 4.0.0), with <https://developers.cloudflare.com/fundamentals/api/>, read on 2026-12-04: the bearer API token;
the `{success, errors, result, result_info}` answers; `GET /zones`; `GET /zones/{zone_id}/ssl/certificate_packs`;
`GET /accounts/{account_id}/registrar/registrations` (cursor pages - it takes the place of the older registrar
domains list); IP Access rules of an account or a zone (`GET`, `POST`, `DELETE
.../firewall/access_rules/rules`); `POST /zones/{zone_id}/purge_cache`. Labels and descriptions are our own words.

## Signing in

**An API token**: in Cloudflare, **My Profile** → **API Tokens** → **Create Token**, with the permissions the actions
use - Zone: Zone Read and SSL and Certificates Read; Account: Registrar Domains Read (for registered domains) and
Account Firewall Access Rules Edit (for rules across the account) or Zone: Firewall Services Edit (for a zone's);
Zone: Cache Purge. It is sent as a bearer token. Also give the account's id (on the account's home page, **Account
ID**) for registered domains and account-wide rules.

## Actions

- **Find zones** (`list_zones`): all, by domain or status; each with its `id`, `name`, `status` and `plan`.
- **List a zone's certificates** (`list_certificate_packs`): every pack, or only active ones; each with `hosts`,
  `status`, `certificate_authority` and `certificates` (each with its `hosts`, `issuer`, `status` and `expires_on`).
- **List registered domains** (`list_domains`): soonest to expire first (or by name), with `expires_at`,
  `auto_renew`, `status` and `locked`.
- **Block an address** (`block_address`): an IP Access rule - `block` by default, or a challenge, or `whitelist` -
  for an IP, an IPv6 address, a range (`/16` or `/24` for IPv4, `/32`, `/48` or `/64` for IPv6), an AS number or a
  country; across the account or on one zone, with a note. What the value is is worked out from it when not given.
- **Find IP Access rules** (`list_access_rules`) and **Remove an IP Access rule** (`delete_access_rule`): by address,
  mode or a word of the note.
- **Clear the cache** (`purge_cache`): pages by their addresses, or the whole zone's cache.

## Not done

- DNS records, page and redirect rules, WAF custom rules and lists, Workers, analytics, and Cloudflare's
  notifications (their webhooks): the app gives no actions or triggers for them yet.
- Signing in with the older global API key and email.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - active zones over two pages, a
zone's certificates, registered domains over two cursor pages, an address blocked across the account, a range challenged
on one zone, rules found by their note, a rule removed, two pages cleared from the cache, and a token without the
permission.

```sh
openduct app check apps/cloudflare --bar 80
openduct app test apps/cloudflare
```
