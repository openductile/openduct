# The `mongodb_cdc` connector

## From mongodb_cdc

Every document inserted, updated, replaced and deleted in chosen collections of MongoDB 6.0 or later (change data
capture), from MongoDB's change streams, with MongoDB's own Rust driver. The database is a replica set or a sharded
cluster, as MongoDB Atlas is; a single server has no change streams (a single-node replica set will do).

Each change is one message, keyed by collection and document id (`shop.orders/6738a1f2c4e5d6a7b8c9d0e1`), with the
same shape as the other change capture connectors':

```json
{"op":"update","table":"shop.orders","before":{"_id":2,"total":5.00,"status":"new"},"after":{"_id":2,"total":5.00,"status":"paid"},"changes":{"updated":{"status":"paid"},"removed":[]},"committed":"2026-11-15T09:47:02.481Z"}
```

- `op` is `insert`, `update`, `replace` or `delete`, or `snapshot` for a document that was already there; a
  collection dropped or renamed gives `drop` or `rename`.
- `after` is the whole document as it is now (looked up for an update), `null` after a delete. `before` is the
  document as it was, when the collection keeps it
  (`db.runCommand({collMod: "orders", changeStreamPreAndPostImages: {enabled: true}})`); without that, a delete's
  `before` is its key (`{"_id": ...}`) and an update's is `null`.
- `changes` (updates only) is what the update set and removed.
- Values are plain JSON: object ids as their hex, dates as UTC times, decimals exact, UUIDs as UUIDs, other binary
  data as `\x` and hex.
- The `mongodb-collection` and `mongodb-op` headers say the same as `table` and `op`.

The pipeline saves the change stream's resume token once the changes before it are in the topic, and a restart
carries on after the last stored change. The server keeps changes for as long as its oplog holds them: a
pipeline stopped longer than that cannot carry on, and says so.

The first time the pipeline starts, it notes where the change stream begins, reads the documents already in the
collections, then reads the stream from the noted point, so a change made in between comes after the document it
changed.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `mongodb+srv://name` (as Atlas gives it) or `mongodb://host:port,host:port/?replicaSet=name`. Options after `?` are MongoDB's own; the login is a setting of its own. |
| `username`, `password` | none | The login: `secret:MONGO_USER` and `secret:MONGO_PASSWORD`. The user needs to read the collections (the `read` role on their database is enough). |
| `auth_source` | `admin` | The database the user is defined in. |
| `collections` | required | The collections to read, as `database.collection`: `[shop.orders, shop.customers]`. |
| `snapshot` | `true` | `false` reads only the changes made from the first start on, not the documents already there. |
| `tls` | as the URL says | `true` to connect with TLS; `mongodb+srv://` turns it on by itself. |
| `ca` | public CAs | Trust only the CA in this PEM: `file:/etc/openduct/mongo-ca.pem`. |
| `client_cert`, `client_key` | none | A client certificate and its key, as PEM. |

A refused password, a collection that is not there, a single server, or a place that is no longer in the oplog
stops the pipeline with the reason. A dropped connection or a new primary is followed by the driver.

```yaml
name: orders-in
from:
  mongodb_cdc:
    url: mongodb+srv://cluster0.abcde.mongodb.net
    username: secret:MONGO_USER
    password: secret:MONGO_PASSWORD
    collections: [shop.orders, shop.customers]
to:
  topic: orders
```

Only one copy of a pipeline reading a change stream runs at a time. The
[catalog-changes example](../../examples/pipelines/catalog-changes) keeps the latest of each product for a search index.
