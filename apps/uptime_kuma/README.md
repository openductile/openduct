# Uptime Kuma

Your own [Uptime Kuma](https://github.com/louislam/uptime-kuma): each monitor's status and response time, a monitor's
uptime over hours or days, a heartbeat pushed from a job, and a run each time a monitor goes down or comes back up.

## Source

Written by hand from Uptime Kuma's wiki (<https://github.com/louislam/uptime-kuma/wiki>, read 2026-12-04): Badge,
Prometheus Integration and Prometheus API Keys; and, where the wiki leaves it to the code, its source:
`server/routers/api-router.js` (the push address and its `{ok, msg}` answer, the badge's N/A) and
`server/notification-providers/webhook.js` (the webhook notification's `{heartbeat, monitor, msg}`). Uptime Kuma has
no other HTTP API: its own pages talk to it over a socket. Labels and descriptions are our own words.

## Signing in

- **Address**: your Uptime Kuma's, such as `https://status.example.com`.
- **API key** (for **Every monitor's status** only): **Settings** → **API Keys** → **Add API Key**. It is sent as the
  password of a basic sign-in with no user name, as the wiki says.
- **Webhook token** (for the trigger only): any long random text you choose.

## Actions

- **Every monitor's status** (`list_monitors`): read from `/metrics` - each monitor's `name`, `type`, `url`,
  `hostname`, `status` (1 up, 0 down, 2 pending, 3 maintenance) and last `response_time_ms`.
- **A monitor's uptime, status or response time** (`read_badge`): one figure from a monitor's badge - `uptime` (in
  percent, over `hours`, 24 when empty; 168 is a week, 720 thirty days), `status`, `ping`, `avg-response`, `cert-exp`
  (days) or `response`. Gives the badge's `label`, its `text` (`99.82%`) and the `number` in it. Uptime Kuma makes
  badges only for monitors on a **published status page**; the others give `N/A` (and no number). Badges are cached
  for five minutes.
- **Push a heartbeat** (`push`): for a **Push** monitor - `up` or `down`, a message and a time in milliseconds - so
  Uptime Kuma alerts when a job's heartbeat does not arrive in time.

## Triggers

- **A monitor down or up again** (`monitor_changed`): each alert Uptime Kuma sends to a **Webhook** notification -
  `heartbeat` (`status` 0 down or 1 up, `msg`, `time`, `localDateTime`, `ping`), `monitor` (`id`, `name`, `url`,
  `type`, `hostname`) and `msg` (the alert's text). To set it up: **Settings** → **Notifications** → **Setup
  Notification**, type **Webhook**, the workflow's address as the Post URL, body **Preset - application/json**, and
  under **Additional Headers** `{"X-OpenDuct-Token": "<the credential's webhook token>"}`; then turn it on for the
  monitors. A delivery with another token is refused; the form's **Test** (no heartbeat) is answered and runs
  nothing.

## Not done

- Adding, pausing or changing monitors, maintenance windows and status pages: Uptime Kuma offers those only over its
  own socket, not over HTTP.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - two monitors from the metrics, a
week's uptime badge, a badge for a monitor on no status page, a heartbeat pushed, a push token not found, and a webhook
alert with the right token, a test, and a wrong token.

```sh
openduct app check apps/uptime_kuma --bar 80
openduct app test apps/uptime_kuma
```
