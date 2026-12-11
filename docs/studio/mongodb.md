# MongoDB

A workflow finds, inserts, updates and deletes the documents of a MongoDB collection, and puts them through an
aggregation pipeline, with the `mongodb` step. In the builder it is *MongoDB*. It works with MongoDB itself and with
Atlas, over OpenDuct's own MongoDB client (the one the vector store and agents' memory use).

```yaml
format: 2
steps:
  - name: open_orders
    mongodb:
      credential: shop-mongo
      collection: shop.orders                     # database.collection
      action: find
      filter: { status: open, total: { $gt: "{{ value.min }}" } }
      projection: { _id: 0, number: 1, total: 1 }
      sort: { total: -1 }
      limit: 50
  - name: add
    mongodb:
      credential: shop-mongo
      collection: shop.orders
      action: insert
      document: { number: "{{ value.number }}", status: open, total: "{{ value.total }}" }
  - name: paid
    mongodb:
      credential: shop-mongo
      collection: shop.orders
      action: update
      filter: { _id: { $oid: "{{ value.id }}" } }
      update: { $set: { status: paid, paid_at: { $date: "{{ value.at }}" } } }
  - name: per_status
    mongodb:
      credential: shop-mongo
      collection: shop.orders
      action: aggregate
      pipeline:
        - { $match: { placed: { $gte: { $date: "2026-12-01T00:00:00Z" } } } }
        - { $group: { _id: $status, orders: { $sum: 1 }, total: { $sum: $total } } }
```

| Action | Settings | The answer |
|---|---|---|
| `find` | `filter`, `projection`, `sort`, `limit` (100 unless it says, at most 10,000), `skip` | `documents`, `count`, and `more` when there were more than the limit |
| `insert` | `document` (one) or `documents` (a list, up to 1,000; or `{{ }}` that gives one) | `inserted` and `ids`: each document's `_id`, given one when it has none |
| `update` | `filter`, `update` (operators such as `$set`, `$inc`, `$push`; or a pipeline), `many`, `upsert` | `matched`, `modified`, and `upserted`: the `_id` of a document made by `upsert` |
| `delete` | `filter`, `many` | `deleted` |
| `aggregate` | `pipeline` (a list of stages), `limit` | `documents`, `count`, `more` |

- **Operators are written in the step, values in `{{ }}`.** `$gt`, `$in`, `$set` and the pipeline's stages are
  written as they are; a value worked out in the run is data. A value that holds an operator - someone sending
  `{"$ne": null}` as an email address to match every customer - is refused before anything is sent. A whole filter
  may be `{{ }}` too: then it matches field by field, without operators.
- **Ids and dates** are written as MongoDB's Extended JSON writes them: `{ $oid: "..." }` is an object id and
  `{ $date: "..." }` a date (ISO 8601 text, or milliseconds since 1970). In the answer an object id is its 24
  characters of text, a date ISO 8601 text.
- **Update and delete** change one document unless `many: true`. They need a `filter`; `{}` with `many: true`, every
  document of the collection, is refused unless the step also says `all: true` - also when the filter is worked out
  to nothing in the run.
- **Limits:** a find or an aggregation gives one batch, `limit` documents at most; an answer of more than 16 MiB is
  refused; MongoDB is told to stop after 55 seconds, and OpenDuct stops waiting after 60.
- **Test and Preview.** A test run sends nothing: it shows the command it would send. A preview runs `find` and an
  `aggregate` that only reads, for real; an insert, update, delete, or a pipeline with `$out` or `$merge`, is shown,
  not sent.
- **This machine's own network:** a server whose name leads to the machine itself, its local network or a cloud's
  metadata address is refused unless OpenDuct is started with `--allow-private-network`.

## The credential

A `mongodb` credential: `url` (`mongodb://host:27017` or several hosts, or `mongodb+srv://cluster0.abcde.mongodb.net`
for Atlas - its hosts are checked to be in the cluster's own domain), `username` and `password` (signed in with
SCRAM-SHA-256), `auth_source` (where the user is kept: `admin` unless it says), `tls` (on for `mongodb+srv`), and `ca`
(PEM) for a server whose certificate the system does not trust. The user name and password go in their own fields,
never in the url. The step talks to the replica set's primary.

Not yet: sign-in other than SCRAM-SHA-256 (x.509, LDAP, Kerberos, AWS IAM); transactions across several steps; change
streams as a trigger in a workflow (the `mongodb_cdc` [connector](../connectors.md) reads them into a topic); reading
from a secondary; GridFS files. Oracle is not reached: there is no pure-Rust Oracle client OpenDuct could use.
