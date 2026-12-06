# The `http` connector

## From http

Asks a URL on a schedule and turns the answer into messages.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | The URL. `{position}` in it is replaced by the position, URL-encoded. |
| `method` | `GET` | `GET` or `POST`. |
| `body` | none | The body of a `POST`. `{position}` is replaced here too. |
| `headers` | none | Headers to send, for example `{ Authorization: secret:API_TOKEN }`. |
| `every` | `60s` | How often to ask: `500ms`, `30s`, `5m`, `1h`, `1d`. |
| `records` | the answer | An expression giving the list of records in the answer (the answer is `value`). Each record is one message. Without it, an answer that is a list gives one message per item, and anything else one message. |
| `position` | none | An expression giving where to carry on from next time (the records are `records`, the answer `value`), such as `math.greatest(records.map(r, r.seq))`. It is saved once the messages are written. A page with no records keeps the position where it was, when it is worked out from the records. |
| `start` | empty | The position the first request uses. |
| `next` | none | An expression giving the next page's URL, or null when there is none. Pages are followed within one poll, up to `max_pages`. |
| `max_pages` | `100` | The most pages one poll follows. |
| `format` | `json` | `json`, or `text` for an answer that is not JSON (one message, the whole text). |

```yaml
from:
  http:
    url: https://api.example.com/v2/tickets?since={position}
    every: 1m
    headers: { Authorization: secret:TICKETS_TOKEN }
    records: value.tickets
    position: max(records, t -> t.updated_at)
    next: value.next_page
    start: "2026-01-01T00:00:00Z"
```
