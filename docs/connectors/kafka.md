# The `kafka` connector

## From kafka

Reads topics of another cluster that speaks the Kafka protocol: Apache Kafka 2.4 or later, another OpenDuct, or a
hosted service built on Kafka, such as Confluent Cloud, Amazon MSK or Aiven. Each message keeps its key, value and
headers, and gains `kafka-topic`, `kafka-partition` and `kafka-offset` headers saying where it came from. A message
with no value (a deletion, on a topic that keeps the latest value of each key) reads as `null`.

The pipeline reads as a member of a consumer group in that cluster, with Kafka's standard consumer protocol:
copies of the pipeline share the topics' partitions, and so can any other consumer in the same group. Each
partition's offset is committed in the group only once what was read is in the topic, so the cluster's own tools
show how far the pipeline has got, and a restart carries on from there.

| Setting | Default | Meaning |
|---|---|---|
| `brokers` | required | One or more `host:port` to start from (port 9092 if none is given), as a list or as text with commas. The cluster names its other brokers itself. |
| `topics` | required | The topics to read: `[orders, payments]`. |
| `group` | `openduct-<pipeline name>` | The consumer group in the other cluster. |
| `start` | `earliest` | Where a partition the group has never read starts: `earliest` (everything the cluster still keeps) or `latest` (only what comes next). |
| `tls` | `false` | `true` to connect with TLS, as hosted clusters ask for. |
| `ca` | the system's CAs | With `tls: true`, trust only the CA in this PEM, for a cluster with a private CA: `file:/etc/openduct/kafka-ca.pem`. |
| `client_cert`, `client_key` | none | With `tls: true`, a client certificate and its key, as PEM, for a cluster that knows its clients that way. |
| `sasl` | none | Sign in with a username and password: `scram-sha-512`, `scram-sha-256` or `plain`. `plain` sends the password as it is, so it needs `tls: true`. |
| `username`, `password` | none | The login, with `sasl`: `secret:KAFKA_USER` and `secret:KAFKA_PASSWORD`. |
| `client_id` | `openduct-<pipeline name>` | The name the cluster sees in its logs and quotas. |

Batches compressed with gzip, snappy, lz4 or zstd are read. Messages of a transaction that was aborted are read
too, as Kafka's own consumers do unless told otherwise. If the cluster removed messages (its retention) before
the pipeline read them, the pipeline carries on from the oldest message still there, and the log says how many
were lost.

A topic the cluster does not have, a refused password, a certificate that is not trusted, ACLs that do not let the
pipeline read, or a cluster older than Kafka 2.4 stops the pipeline with the reason. A leader that moves or a
broker that restarts is tried again. Amazon MSK's IAM sign-in is not supported yet: use its SASL/SCRAM or TLS
client certificate sign-in.

```yaml
name: orders-from-msk
from:
  kafka:
    brokers: b-1.orders.kafka.us-east-1.amazonaws.com:9096, b-2.orders.kafka.us-east-1.amazonaws.com:9096
    topics: [orders]
    tls: true
    sasl: scram-sha-512
    username: secret:KAFKA_USER
    password: secret:KAFKA_PASSWORD
to:
  topic: orders
```

The [paid-orders example](../../examples/pipelines/paid-orders) reads a shop's order events this way.

## To kafka

Writes to a topic of another Kafka-protocol cluster. A message with a key goes to the partition Kafka's own
clients choose for that key, so it lands with what they write under it; messages without a key go to the
partitions in turn. The key, value and headers are written as they are.

A batch counts as stored once every replica the topic asks for has it (`acks=all`), and only then is the
pipeline's progress committed. A batch the cluster did not confirm in time is sent again, so after a failure a
message can arrive twice.

| Setting | Default | Meaning |
|---|---|---|
| `brokers`, `tls`, `ca`, `client_cert`, `client_key`, `sasl`, `username`, `password`, `client_id` | | As for reading. |
| `topic` | required | The topic to write to. It has to exist: the pipeline does not create it. |
| `compression` | `none` | `gzip`, `snappy`, `lz4` or `zstd`, for smaller batches on a cluster billed by the byte. |

A message larger than the topic takes (its `max.message.bytes`), or one the topic refuses (one with no key, on a
topic that keeps the latest value of each key), goes to `on_error.topic` with the cluster's reason.

```yaml
name: orders-to-confluent
from:
  topic: orders
to:
  kafka:
    brokers: pkc-12345.us-east-1.aws.confluent.cloud:9092
    topic: orders
    tls: true
    sasl: plain
    username: secret:CONFLUENT_API_KEY
    password: secret:CONFLUENT_API_SECRET
    compression: lz4
on_error:
  topic: orders-refused
```
