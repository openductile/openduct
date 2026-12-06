# Caddy

Your [Caddy](https://caddyserver.com) web server's own admin API: the sites it serves and the upstreams behind its
reverse proxies with their failures, its config read or changed at any path, and its local certificate authority.

## Source

Written by hand from Caddy's admin API reference, <https://caddyserver.com/docs/api> (read on 2026-12-04), and the
admin options in `admin.go` of `github.com/caddyserver/caddy` (who may call the endpoint, and its error answers).
Labels and descriptions are our own words.

## Signing in

The admin endpoint has no key: the credential holds its address, `http://localhost:2019` by default. Caddy takes a
request only when its address (its `Host`) is one the endpoint listens on or lists in `origins`; for OpenDuct on
another machine, set the endpoint's address with the `admin` global option and list in `origins` the address
OpenDuct calls it by - on a private network only, as anyone who reaches it can change the server.

## Actions

- **List the sites** (`list_sites`): the routes of one HTTP server (`srv0` for a Caddyfile's sites): `hosts` (those
  of the route's first set of matchers, which is where a Caddyfile puts a site's names), `handlers`, `terminal`.
- **List the upstreams** (`list_upstreams`): each backend's `address`, `num_requests` (handled now) and `fails`
  (remembered by passive health checks).
- **Read the config** (`get_config`): the running config as JSON, whole or at a path.
- **Change the config** (`set_config`): a JSON value put at a path - an object created or replaced, a list added to
  at its end; applied at once.
- **Remove from the config** (`remove_config`): the value at a path taken out; applied at once.
- **The local certificate authority** (`get_ca`): its names, root and intermediate certificates.

## Not done

Loading a whole config (`/load`), stopping Caddy (`/stop`), adapting a Caddyfile, `@id` shortcuts and `If-Match`
checks. Caddy's admin API does not list the certificates it manages for sites, nor when they expire: a workflow
reads that from the site itself (an `openssl` command step - see the template that warns before certificates
expire).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - the sites of a Caddyfile, the
upstreams, the listen addresses, a route added and removed, a route that is not there, and a call from an address not in
the origins (both refused).

```sh
openduct app check apps/caddy --bar 80
openduct app test apps/caddy
```
