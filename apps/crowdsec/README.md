# CrowdSec

Your own [CrowdSec](https://www.crowdsec.net)'s decisions - the addresses it bans or challenges, why and until when -
looked up or taken as they change, and a run for each new decision or each alert it sends. The app talks to your
CrowdSec's Local API, at the address you give.

## Source

Written by hand from the Local API's description,
<https://github.com/crowdsecurity/crowdsec/blob/master/pkg/models/localapi_swagger.yaml> (version 1.0.0), with the
HTTP notification plugin's page, <https://docs.crowdsec.net/docs/local_api/notification_plugins/http>, read on
2026-12-04: the bouncer key in `X-Api-Key`; `GET /v1/decisions` (a list, or null for none) and `GET
/v1/decisions/stream` (`{new, deleted}`); the plugin's list of alerts and its `headers`. Labels and descriptions are
our own words.

## Signing in

**Your CrowdSec Local API's address and a bouncer key**: the address the Local API listens on (such as
`http://crowdsec.home.example:8080`, reached from where the workflows run), and a key made for the workflows alone,
on the CrowdSec server: `cscli bouncers add openduct`. It is sent in the `X-Api-Key` header and reads decisions.

For the **alert** trigger, also a token of your own (any long random text) in **webhook token**: the HTTP plugin sends
it with each alert, and alerts without it are refused.

## Actions

- **Find decisions** (`list_decisions`): the active decisions for an IP address (and the ranges that hold it), a
  range, or a scope and value; of a type (`ban`, `captcha`); from some origins (`crowdsec` for your own engine, `cscli`
  for those made by hand, `CAPI` and `lists` for the community's) or scenarios. Each has `value`, `scope`, `type`,
  `scenario`, `duration` and `until`. None gives an empty list.
- **Decisions added and removed** (`get_changes`): what changed since this key last asked - `new` and `deleted` -
  or every active decision from the start, as a firewall asks to stay in step. Asking moves the key's place on.

## Triggers

- **A new decision** (`new_decision`): each new decision of your own engine and of those made by hand (or of the
  origins named), asked for every minute. The first poll only notes what is there.
- **An alert** (`alert`): each alert CrowdSec's HTTP notification plugin sends, as it happens - `scenario`,
  `message`, `source` (`scope`, `value`, `ip`, `range`, `cn`, `as_name`), `events_count`, `start_at`, `stop_at` and
  the `decisions` taken; alerts sent together are a run each. Set up on the CrowdSec server: in
  `/etc/crowdsec/notifications/http.yaml`, the workflow's address as `url`, `method: POST`, the default format (the
  alerts as JSON), and under `headers` `X-OpenDuct-Token: <the credential's webhook token>` and `Content-Type:
  application/json`; then name `http_default` under `notifications` in `/etc/crowdsec/profiles.yaml` and restart
  CrowdSec. `cscli notifications test http_default` sends a test alert.

## Not done

- Alerts, adding and deleting decisions, machines and bouncers: these need a machine's sign-in, which posts its login
  and password as JSON for a token - an app file cannot do that sign-in yet. Add decisions with `cscli decisions add`.
- The Central API and the console.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - one address's decisions, an
address with none, what changed since the key last asked, a removed key, a poll that runs one new ban, two alerts sent
together, and an alert with the wrong token refused.

```sh
openduct app check apps/crowdsec --bar 80
openduct app test apps/crowdsec
```
