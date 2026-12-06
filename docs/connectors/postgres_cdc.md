# The `postgres_cdc` connector

## From postgres_cdc

Every row inserted, updated and deleted in chosen tables of PostgreSQL 10 or later (change data capture), from
the database's own logical replication with its built-in `pgoutput` plugin, so nothing is installed on the
database. Hosted databases (Amazon RDS and Aurora, Google Cloud SQL, Azure Database for PostgreSQL, and others)
call it logical replication and have a setting for it.

Each change is one message, keyed by table and primary key (`public.orders/1002`) so one row's changes stay in
order. The value says what happened:

```json
{"op":"update","table":"public.orders","before":null,"after":{"id":1002,"status":"paid","total":12.50},"lsn":"0/1A2B6D0","committed":"2026-11-15T09:47:02.481Z"}
```

- `op` is `insert`, `update`, `delete` or `truncate`, or `snapshot` for a row that was already there.
- `after` is the row as it is now (`null` after a delete). `before` is what PostgreSQL sends of the row before: by
  default, for a delete its key, and for an update its key only when the key changed (otherwise `null`). For the
  whole row before every update and delete, give the table `ALTER TABLE ... REPLICA IDENTITY FULL`.
- Values keep their types: whole numbers and decimals exact as stored, booleans as `true` and `false`, `json` and
  `jsonb` as JSON. Everything else (dates, times, ids, arrays, bytes) is the text PostgreSQL writes for it.
- A large value an update left unchanged is not sent again by PostgreSQL: it is left out of `after` and named in
  `unchanged`.
- The `pg-table`, `pg-op` and `pg-lsn` headers say the same as `table`, `op` and `lsn`.

The first time the pipeline starts, it reads the rows already in the tables (`op` `snapshot`), as they were at the
moment it began, then the changes made from that moment on, so nothing falls between the two. A stop while it is
reading the tables reads them again at the next start.

The pipeline keeps its place in a **replication slot**, and confirms a transaction to it only once its rows are in
the topic. While the pipeline is stopped, the database keeps the changes for it, which takes disk space. When
you retire a pipeline, remove its slot: `SELECT pg_drop_replication_slot('openduct_orders_in');`.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `postgres://host:port/database` (port 5432 if none is given). |
| `username`, `password` | required, none | The login: `secret:PG_USER` and `secret:PG_PASSWORD`. The user needs the `REPLICATION` attribute and may read the tables. |
| `tables` | none | The tables to read, as `schema.table` (`public` if no schema is given): `[public.orders, public.customers]`. Names are matched as PostgreSQL stores them. |
| `publication` | `openduct_<pipeline name>` | The publication naming the tables. Made from `tables` if it is not there; one an administrator made is used as it is, and then `tables` can be left out. |
| `slot` | `openduct_<pipeline name>` | The replication slot keeping the pipeline's place. |
| `snapshot` | `true` | `false` reads only the changes made from the first start on, not the rows already there. |
| `tls` | `false` | `true` to connect with TLS, as hosted databases ask for. |
| `ca` | the system's CAs | With `tls: true`, trust only the CA in this PEM: `file:/etc/openduct/rds-ca.pem`. |
| `client_cert`, `client_key` | none | With `tls: true`, a client certificate and its key, as PEM. |

The database needs `wal_level = logical`. Making the publication needs ownership of the tables; making the slot
needs the `REPLICATION` attribute (`ALTER ROLE ... REPLICATION`). Signing in is with SCRAM-SHA-256 (the
database's default) or MD5, and with a password sent as it is only over TLS. The server's SCRAM proof is checked
too, so a stand-in that does not know the password is found out.

A database without logical replication, a refused password, a table that is not there, or a user without the
rights stops the pipeline with the reason. A dropped connection or a restarting database is tried again, from
the slot's last confirmed place.

```yaml
name: orders-in
from:
  postgres_cdc:
    url: postgres://orders.abc123.us-east-1.rds.amazonaws.com:5432/shop
    username: secret:PG_USER
    password: secret:PG_PASSWORD
    tls: true
    tables: [public.orders, public.order_lines]
to:
  topic: orders
```

Only one copy of a pipeline reading a slot runs at a time. The [order-changes example](../../examples/pipelines/order-changes)
turns an orders table into a stream of what happens to each order.
