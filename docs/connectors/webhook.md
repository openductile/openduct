# The `webhook` connector

## From webhook

Receives HTTP POSTs, each body one message. A sender gets `202 Accepted` only once its message is in the topic,
so a delivery that was acknowledged is never lost. A sender that gets anything else can send again.

| Setting | Default | Meaning |
|---|---|---|
| `listen` | `127.0.0.1:8080` | Where to listen. `0.0.0.0:8080` accepts other machines. |
| `path` | `/` | The path deliveries are posted to. |
| `secret` | none | Check each body's HMAC-SHA256 signature against this key, refusing unsigned or wrongly signed deliveries with `401`. |
| `signature_header` | `X-Signature` | The header carrying the signature, as hex, with or without a `sha256=` prefix. |
| `max_body_kib` | `1024` | The largest body accepted. A larger one gets `413`. |
| `keep_headers` | none | Request headers to keep as message headers, for example `[X-Event-Type, X-Request-Id]`. |
| `format` | `json` | `json` (a body that is not JSON gets `400`), or `text`. |

The other answers a sender can get: `404` for another path, `405` for a method other than POST, and `503` when the
pipeline is too far behind or did not store the message within 30 seconds (send again). A connection that has not
finished sending its headers within 10 seconds is closed, and at most 1,024 connections are served at once.

```yaml
from:
  webhook:
    listen: 0.0.0.0:8080
    path: /hooks/payments
    secret: secret:PAYMENTS_WEBHOOK_SECRET
    keep_headers: [X-Event-Type]
```
