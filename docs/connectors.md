# Connectors

A connector lets a [pipeline](pipelines.md) read from a system that is not a topic, or write to one. Name the
connector under `from:` or `to:` in place of `topic:`:

```yaml
name: orders-in
from:
  http:
    url: https://api.example.com/orders?updated_since={position}
    every: 30s
    headers: { Authorization: secret:SHOP_API_TOKEN }
    records: value.orders
    position: max(records, r -> r.updated_at)
to:
  topic: orders
```

```yaml
name: orders-search
from:
  topic: orders
to:
  elasticsearch:
    url: https://search.example.com:9200
    index: orders
    api_key: secret:ES_API_KEY
```

**One side of every pipeline is a topic.** To move data from one system to another, use two pipelines with a
topic between them. Everything that came in can then be read again, by another pipeline or after a mistake, and a
slow or broken destination never makes the source wait.

`where`, `let`, `each`, `map`, `key` and `headers` work the same with a connector on either side.

## Secrets

Passwords, tokens and keys never sit in a pipeline file, and are never read from the environment. A setting written
`secret:NAME` names a secret:

- **In the studio:** the workspace's credential named `NAME` (Credentials page). A credential with one field gives
  it; for one with several, name the field: `secret:warehouse.password`. A workspace's pipeline sees only its own
  workspace's credentials, and replacing one there takes effect without a restart.
- **On the command line** (`openduct pipeline run --secrets-file secrets.env`): the line `NAME=value` of that file.
  The file must be readable by its owner alone (`chmod 600`); OpenDuct refuses one others may read.

```yaml
    api_key: secret:ES_API_KEY
    password: secret:warehouse.password
```

On the command line only, `file:/path` also reads a file, trimmed: a certificate, or a secret mounted by Docker or
Kubernetes (`file:/run/secrets/db-password`). A pipeline in the studio reads no file on the server. `env:` is refused
everywhere, with where to put the secret instead.

No message, log line or error ever shows a setting's value. `openduct pipeline check` checks a file without
looking the secrets up, so it can run where they are not present.

## This machine's own network

In the studio, a pipeline's connectors reach only the internet unless OpenDuct is started with
`--allow-private-network`: an address on this machine's network - localhost, the private ranges, link-local (a
cloud's metadata service among them) - is refused, with that flag named, whether a setting gives the address, a name
resolves to it, or a redirect leads to it. So no workspace's pipeline can read what sits beside the server. Turn it
on when your databases, brokers or devices are on that network, as a self-hosted install's often are (the Compose
setup does). The same flag lets a studio pipeline open a device on the server's own machine: a serial port or a CAN
interface. On the command line (`openduct pipeline run`), run by whoever runs the machine, every address is
reachable and every device may be opened.

Web-based connectors are checked at every connection; the others (databases, MQTT, Modbus, OPC UA, BACnet, ROS 2, Kafka)
have their hosts checked as the pipeline starts.

## Delivery

- **From a connector to a topic:** messages are written to the topic first, then the connector's position (where
  it got to) is saved under the pipeline's group. A restart carries on from the saved position. A message written
  just before a stop can be written again after it.
- **From a topic to a connector:** the topic's progress is committed only once the connector has stored the
  messages. A stop in between means they are stored again. Connectors that can, store a message by its key (an
  Elasticsearch document id, for example), so storing it again replaces it rather than adding a second copy.
- **A message a connector refuses** (Elasticsearch rejects a document, say) goes to the pipeline's
  `on_error.topic` with the reason, as a message an expression could not handle does. Without one, the pipeline stops.
- **Failures that pass**, such as a dropped connection, a timeout, `429 Too Many Requests` or a `5xx` answer, are
  tried six times, with waits of half a second, then 1, 2, 4 and 8 seconds between. If they last longer, the
  pipeline stops without committing anything it has not stored, and starts again from there.

## The connectors

Each has a page of its own, with its settings, an example and what it writes.

| Connector | What it is | Reads | Writes |
|---|---|---|---|
| [`http`](connectors/http.md) | an HTTP API, asked again and again | yes |  |
| [`webhook`](connectors/webhook.md) | calls another system makes to OpenDuct | yes |  |
| [`mqtt`](connectors/mqtt.md) | an MQTT broker's topics (MQTT 3.1.1 or 5) | yes | yes |
| [`modbus`](connectors/modbus.md) | registers of a Modbus device, over TCP or a serial line (RTU) | yes |  |
| [`opcua`](connectors/opcua.md) | nodes of an OPC UA server | yes |  |
| [`bacnet`](connectors/bacnet.md) | properties of a BACnet/IP device | yes | yes |
| [`serial`](connectors/serial.md) | a device on a serial line (RS-232, RS-485) | yes | yes |
| [`can`](connectors/can.md) | a CAN bus, through Linux SocketCAN | yes | yes |
| [`ros2`](connectors/ros2.md) | ROS 2 topics, through rosbridge | yes | yes |
| [`kafka`](connectors/kafka.md) | another Kafka cluster | yes | yes |
| [`postgres_cdc`](connectors/postgres_cdc.md) | every change to PostgreSQL tables | yes |  |
| [`mysql_cdc`](connectors/mysql_cdc.md) | every change to MySQL tables | yes |  |
| [`mongodb_cdc`](connectors/mongodb_cdc.md) | every change to MongoDB collections | yes |  |
| [`salesforce`](connectors/salesforce.md) | Salesforce records | yes | yes |
| [`servicenow`](connectors/servicenow.md) | ServiceNow records | yes | yes |
| [`snowflake`](connectors/snowflake.md) | Snowflake tables | yes | yes |
| [`elasticsearch`](connectors/elasticsearch.md) | an Elasticsearch index |  | yes |
| [`s3`](connectors/s3.md) | files in S3-compatible storage |  | yes |

## Coming next

Change capture from SQL Server.
