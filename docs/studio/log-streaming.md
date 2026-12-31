# Log streaming

The installation's admin can have the studio send its [audit entries](audit-log.md) and its finished runs, as they
happen, to the tools a team already watches: a **webhook** (a SIEM's HTTP collector, or any service), a **syslog**
server, or a **Sentry** project. It is set in **Settings**, under **Log streaming**.

- **What each place takes:** any of *audit entries* (every entry of every workspace, and the installation's
  sign-ins), *every finished run*, or *failed runs* only. A place is on or off; there are at most 10.
- **What an event holds.** An audit entry, whole, as the audit log keeps it (never a secret). A run: its
  workflow (id and name), workspace, run id, how it ended (`done`, `failed`, `skipped`, `waiting`), the step it
  stopped at, the error (at most 4,096 characters), how long it took and what started it - never its records, a
  step's output or a file. A failed step's error may quote what a service answered, without the run's secrets
  ([what an error never says](runs.md#what-an-error-never-says)), so send failed runs only where that may go.
- **In order, tried again, bounded.** Each place has its own queue on each node, sent in order. An event that is
  not taken is tried 5 times, waiting 1, 2, 4 and 8 seconds, then counted as not sent and the next one goes. Up to
  1,000 events wait per place; past that, new ones are dropped and counted. The settings show, per place, what was
  sent, what was not, what was dropped and the last error. An event of more than 64 KiB is sent as its type and a
  note that it was cut.
- **Each node sends its own.** In a cluster, each node sends the entries it wrote and the runs it ran; each event
  says which node (`node`). Events waiting in a queue are lost if the node stops.
- **A try:** the send button sends one test event at once and says what came of it.
- **Secrets:** a webhook's signing secret and a Sentry DSN are sealed like credentials, shown to no one (only
  whether one is kept) and written in no log. Only the installation's admin sees or changes the places; each change
  is in the audit log.

## A webhook

A `POST` of the event as JSON to an `https://` address (`http://` only to this machine), following no redirect, 10
seconds at most. A `2xx` answer is taken; anything else is tried again.

```http
POST /openduct HTTP/1.1
content-type: application/json
x-openduct-event: audit
x-openduct-timestamp: 1796420015
x-openduct-signature: sha256=5f1c…

{"type":"audit","node":"studio.example.com/10.0.0.7:8080","entry":{"action":"workflow.added", …}}
```

With a signing secret, `x-openduct-signature` is `sha256=` and the hex HMAC-SHA256 of
`<x-openduct-timestamp>.<body>` with the secret. To check it, compute the same over the body as received and
compare in constant time; refuse a timestamp more than a few minutes old.

```python
import hmac, hashlib, time

def genuine(secret: bytes, timestamp: str, body: bytes, signature: str) -> bool:
    if abs(time.time() - int(timestamp)) > 300:
        return False
    mine = hmac.new(secret, timestamp.encode() + b"." + body, hashlib.sha256).hexdigest()
    return hmac.compare_digest("sha256=" + mine, signature)
```

## Syslog

A syslog message (RFC 5424) for each event, framed by its length (octet counting, RFC 6587 and RFC 5425), on one
connection kept open and made again when it fails: over TLS (port 6514, the default) or over plain TCP (601 or
514). For TLS, the server's certificate is checked against the public CAs, or against the CA given (PEM). UDP is
not offered: it loses messages silently.

```text
<131>1 2026-12-04T10:00:00.000Z studio.example.com/10.0.0.7:8080 openduct - run - {"type":"run", …}
```

Facility `local0`; severity *error* (`<131>`) for a failed run, *notice* (`<133>`) for a refused request, *info*
(`<134>`) for the rest. The message id is `audit`, `run` or `test`; the message is the event's JSON.

## Sentry

Give the project's DSN (`https://<key>@o0.ingest.sentry.io/<project>`, from the project's *Client Keys*); a
self-hosted Sentry's DSN works the same. Each event is sent as an envelope to the project, with the key in
`X-Sentry-Auth`: a failed run as an *error* (`Orders failed at charge: card declined`), a refused request as a
*warning*, the rest as *info*; the whole event is in the issue's *extra* data. Sending only failed runs to Sentry
is usually what is wanted.

## From a program

With the installation admin's session:

| Request | |
|---|---|
| `GET /api/log-streams` | The places, with `sent`, `failed`, `dropped` and `last_error` on this node; secrets never |
| `POST /api/log-streams` | A new place: `name`, `kind` (`webhook`, `syslog`, `sentry`), `events` (`audit`, `runs`, `failed_runs`), `on`, `address`, `port`, `tls`, `ca`, `secret` |
| `PUT /api/log-streams/<id>` | A change; a `secret` left out or empty keeps the one kept |
| `DELETE /api/log-streams/<id>` | Removed: sent nothing more |
| `POST /api/log-streams/<id>/try` | One test event, sent at once |

```sh
curl -X POST https://studio.example.com/api/log-streams \
  -H 'content-type: application/json' -H "x-openduct-csrf: $CSRF" -b "$COOKIE" \
  -d '{"name": "Security team SIEM", "kind": "syslog", "address": "logs.example.com", "port": 6514,
       "events": ["audit", "failed_runs"]}'
```
