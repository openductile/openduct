# The `mysql_cdc` connector

## From mysql_cdc

Every row inserted, updated and deleted in chosen tables of MySQL 8.0 or 8.4 (change data capture), read from the
server's binary log as a replica reads it, so nothing is installed on the database. Hosted MySQL (Amazon RDS and
Aurora MySQL, Google Cloud SQL, Azure Database for MySQL) has the same settings. MariaDB is not read yet.

Each change is one message, keyed by table and primary key (`shop.orders/1002`), with the same shape as
`postgres_cdc`'s:

```json
{"op":"update","table":"shop.orders","before":{"id":1002,"status":"new","total":12.50},"after":{"id":1002,"status":"paid","total":12.50},"binlog":"binlog.000412:9086","committed":"2026-11-15T09:47:02.000Z"}
```

- `op` is `insert`, `update` or `delete`, or `snapshot` for a row that was already there. MySQL sends the whole row
  before every update and delete.
- Values keep their types: whole numbers and decimals exact, `JSON` as JSON, `ENUM` and `SET` as their text,
  `DATETIME` and `DATE` as MySQL writes them, `TIMESTAMP` in UTC, and binary columns (`BLOB`, `BINARY`) as `\x` and
  hex. `BOOL` is a number in MySQL (`TINYINT(1)`), so it is `1` or `0`.
- `binlog` is where the change is in the binary log; the `mysql-table`, `mysql-op` and `mysql-binlog` headers say
  the same as `table`, `op` and `binlog`.

MySQL keeps no place for a reader, so the pipeline keeps its own: its saved position is the binary log position
after the last transaction whose rows are in the topic (`binlog:binlog.000412:9086`), and a restart carries on from
there. The server keeps its binary logs for `binlog_expire_logs_seconds` (30 days by default): a pipeline stopped
longer than that cannot carry on, and says so.

The first time the pipeline starts, it notes the binary log position, reads the rows already in the tables in one
consistent snapshot, then reads the log from the noted position. Nothing is locked; a change made while the tables
were being read comes after the row it changed, so the topic ends as the tables are.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `mysql://host:port` (port 3306 if none is given). |
| `username`, `password` | required, none | The login: `secret:MYSQL_USER` and `secret:MYSQL_PASSWORD`. The user needs `REPLICATION SLAVE`, `REPLICATION CLIENT` and `SELECT` on the tables. |
| `tables` | required | The tables to read, as `database.table`: `[shop.orders, shop.customers]`. |
| `snapshot` | `true` | `false` reads only the changes made from the first start on, not the rows already there. |
| `server_id` | made from the pipeline name | The server id the pipeline reads as, which MySQL needs to differ from every server and replica. |
| `tls` | `false` | `true` to connect with TLS, as hosted databases ask for. |
| `ca` | the system's CAs | With `tls: true`, trust only the CA in this PEM: `file:/etc/openduct/rds-ca.pem`. |
| `client_cert`, `client_key` | none | With `tls: true`, a client certificate and its key, as PEM. |

The server needs `log_bin` on, `binlog_format = ROW` and `binlog_row_image = FULL` (MySQL 8's defaults), and
`binlog_row_metadata = FULL`, which puts column names in the log: `SET PERSIST binlog_row_metadata = FULL`.
A compressed binary log (`binlog_transaction_compression = ON`) is not read yet. Signing in is with
`caching_sha2_password` (MySQL 8's default; without TLS the password is encrypted to the server's public key) or
`mysql_native_password`.

A setting the server lacks, a refused password, a table that is not there, or a binary log that is gone stops the
pipeline with the reason. A dropped connection or a restarting server is tried again, from the last saved position.

```yaml
name: orders-in
from:
  mysql_cdc:
    url: mysql://orders.abc123.us-east-1.rds.amazonaws.com:3306
    username: secret:MYSQL_USER
    password: secret:MYSQL_PASSWORD
    tls: true
    tables: [shop.orders, shop.order_lines]
to:
  topic: orders
```

Only one copy of a pipeline reading a server's binary log runs at a time. The
[stock-levels example](../../examples/pipelines/stock-levels) keeps a shop's stock levels as they change.
