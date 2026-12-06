# AdGuard Home

Your [AdGuard Home](https://github.com/AdguardTeam/AdGuardHome)'s DNS blocking: queries and blocked queries over a day
or a week, the domains, devices and blocked domains seen most, the query log, whether a domain is blocked and why,
and protection paused or turned on again.

## Source

Written by hand from AdGuard Home's OpenAPI description, `openapi/openapi.yaml` in its repository
(<https://github.com/AdguardTeam/AdGuardHome/tree/master/openapi>, read on 2026-12-04), with its `CHANGELOG.md`.
Labels and descriptions are our own words.

## Signing in

- **Address**: your AdGuard Home's, such as `http://192.168.1.2:3000`. On your own network, OpenDuct reaches it only
  when started with `--allow-private-network`.
- **User name and password**: those you sign in to AdGuard Home's pages with (sent as HTTP basic).

## Actions

- **Statistics** (`get_stats`): over the last `hours` (the statistics' whole period when empty): `num_dns_queries`,
  `num_blocked_filtering`, `num_replaced_safebrowsing`, `num_replaced_safesearch`, `num_replaced_parental`,
  `avg_processing_time`, `top_queried_domains`, `top_blocked_domains` and `top_clients` (each `{name, count}`), and
  `dns_queries` and `blocked_filtering` for each hour or day (`time_units`). AdGuard Home keeps statistics for 24 hours
  unless told otherwise: for a week, set **Settings → General settings → Statistics retention** to 7 days or more.
  `hours` must be whole hours within that.
- **Status** (`get_status`): `running`, `protection_enabled`, `protection_disabled_duration`, `version`, the DNS
  addresses and ports.
- **Pause or turn on protection** (`set_protection`): `enabled` false pauses it - for `minutes`, after which it comes
  back on by itself, or until turned on.
- **The query log** (`query_log`): the latest queries, newest first, of a domain or device when `search` is given:
  `time`, `question` (`name`, `type`), `client` and `client_info.name`, `reason` (`FilteredBlackList` ...), `rules`,
  `status`, `cached`.
- **Is a domain blocked?** (`check_host`): `reason`, `rules`, `service_name` - for every device, or one.

## Not done

Settings, filter lists and rules, clients, DHCP, rewrites, blocked services, safe search, parental control, TLS and
updates.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a week's statistics, a period
longer than kept (refused), the status, protection paused, the query log and a blocked domain checked.

```sh
openduct app check apps/adguard_home --bar 80
openduct app test apps/adguard_home
```
