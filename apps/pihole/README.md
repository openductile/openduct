# Pi-hole

Your [Pi-hole](https://pi-hole.net)'s DNS blocking (Pi-hole 6 and later): queries and blocked queries over the last
day or any period, the domains and devices asked or blocked most, and blocking turned off for a while or on again.

## Source

Written by hand from Pi-hole's API documentation, <https://docs.pi-hole.net/api/> - its OpenAPI files in
`github.com/pi-hole/FTL` (`src/api/docs/content/specs`: `auth.yaml`, `stats.yaml`, `dns.yaml`, `common.yaml`), read on
2026-12-04. Labels and descriptions are our own words.

## Signing in

- **Address**: your Pi-hole's, such as `http://pi.hole` (without `/api` or `/admin`). On your own network, OpenDuct
  reaches it only when started with `--allow-private-network`.
- **Password**: best an **app password** - made in the web interface's settings (**Web interface / API**), and set
  there - which needs no 2FA; or the web interface's password. With no password set on the Pi-hole, any text works.

Pi-hole takes no key on each request: each action signs in (`POST /api/auth`), then makes its request with the
session it gets (`X-FTL-SID`). Pi-hole ends an unused session by itself after its session time-out (30 minutes by
default) and keeps a limited number at once, so use these actions a few times an hour at most.

## Actions

- **The last day's queries** (`summary`): over the last 24 hours, `queries` (`total`, `blocked`, `percent_blocked`,
  `unique_domains`, `forwarded`, `cached`, `types`, `status`, `replies`), `clients` (`active`, `total`) and
  `gravity` (`domains_being_blocked`, `last_update`).
- **Queries over a period** (`summary_between`): from the long-term database, between `from` and `until` (Unix
  seconds): `sum_queries`, `sum_blocked`, `percent_blocked`, `total_clients`.
- **The domains asked for or blocked most** (`top_domains`) and **the devices asking or blocked most**
  (`top_clients`): over the last 24 hours, `count` of them (10 when empty), `blocked` for the blocked ones.
- **Turn blocking off or on** (`set_blocking`): `blocking` false turns it off - for `seconds`, after which it comes
  back on by itself, or until turned on.

## Not done

Signing out after each action (the session runs out by itself), lists, domains, groups, clients, DHCP, the query
log, the network table, settings, Teleporter backups, and Pi-hole 5's older API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action after signing in, a
wrong password and a request Pi-hole cannot read.

```sh
openduct app check apps/pihole --bar 80
openduct app test apps/pihole
```
