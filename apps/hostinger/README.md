# Hostinger

Domains, DNS records, virtual servers (VPS), websites and subscriptions of a [Hostinger](https://www.hostinger.com)
account - a DNS record changed when a site moves, a server restarted, a domain checked before it is bought.

Made by `openduct app from-openapi` from Hostinger's own API description, then finished by hand:
<https://github.com/hostinger/api> at commit `a285dc306fca`, `openapi.json` (Hostinger API 5.1.0, OpenAPI 3.0). The
repository names no licence, so names, labels and descriptions are our own words. Reference:
<https://developers.hostinger.com/>.

## Signing in

- **An API token** (`hostinger`): in the Hostinger panel, **Account → API** (`hpanel.hostinger.com/profile/api`).
  It goes in the `Authorization` header as a bearer token and can do what its owner can.

## Actions

- Domains: **List domains** (`list_domains`, the default), **Look up a domain** (`get_domain`), **Check whether a
  domain is free** (`check_domain_availability`), **Set a domain's name servers** (`set_nameservers`), **Lock a
  domain** (`lock_domain`), **Unlock a domain** (`unlock_domain`).
- DNS: **List a domain's DNS records** (`list_dns_records`), **Change a domain's DNS records**
  (`update_dns_records`), **Check DNS records before changing them** (`validate_dns_records`), **Delete a domain's
  DNS records** (`delete_dns_records`), **Reset a domain's DNS records** (`reset_dns_records`).
- Servers: **List servers** (`list_virtual_machines`), **Look up a server** (`get_virtual_machine`), **Start a
  server** (`start_virtual_machine`), **Stop a server** (`stop_virtual_machine`), **Restart a server**
  (`restart_virtual_machine`), **Look up a server's load** (`get_virtual_machine_metrics`), **Take a snapshot of a
  server** (`create_snapshot`), **Put a server back to its snapshot** (`restore_snapshot`), **List a server's
  backups** (`list_virtual_machine_backups`), **List what was done to a server**
  (`list_virtual_machine_actions`).
- Websites: **List websites** (`list_websites`).
- Billing: **List subscriptions** (`list_subscriptions`), **Turn on auto-renewal** (`enable_auto_renewal`), **Turn
  off auto-renewal** (`disable_auto_renewal`).

## Not done

- Buying: domains, servers and orders, and payment methods.
- The rest of the description's 400 and more operations: hosting internals (databases, PHP, Node.js, cron jobs,
  Git, SSL, files), WordPress, e-mail, Hostinger Reach, e-commerce, firewalls, Docker, SSH keys, WHOIS profiles,
  domain forwarding and transfers, and DNS snapshots.
- List websites by kind (`website_types`, a list in the query).
- Hostinger's webhooks for mail and stores as triggers.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges made from the description's schemas (`tests/`): what each request must send, and an answer that fits,
with made-up names. The refusal is the description's example for a token it does not know ("Unauthenticated").

```sh
openduct app check apps/hostinger
openduct app test apps/hostinger
```
