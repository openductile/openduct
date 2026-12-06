# The `mqtt` connector

## From mqtt

Subscribes to topics on an MQTT broker (MQTT 3.1.1: Mosquitto, EMQX, HiveMQ, AWS IoT Core, and most gateways
devices and PLCs publish to). Each MQTT message is one message, keyed by its MQTT topic, with the MQTT topic also
in the `mqtt-topic` header.

Messages are read with QoS 1 in a persistent session, and each is acknowledged to the MQTT broker only once it is
in the topic. What devices send while the pipeline is stopped is kept by the MQTT broker for its session and
delivered when it starts again; a message that was stored but not yet acknowledged at a sudden stop is delivered
again.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `mqtt://host:port` (port 1883 if none is given), or `mqtts://host:port` for TLS (port 8883). |
| `topics` | required | The MQTT topics to read, for example `[factory/+/temperature, alarms/#]`. `+` is one level, `#` the rest. |
| `qos` | `1` | `1`, or `0` for messages the MQTT broker sends once and does not keep. |
| `client_id` | `openduct-<pipeline name>` | The session's name. Keep it the same between runs, or the MQTT broker forgets what it kept. |
| `clean_session` | `false` | `true` starts a new session each time, so nothing sent while stopped is kept. |
| `username`, `password` | none | The login, for example `secret:MQTT_USER` and `secret:MQTT_PASSWORD`. |
| `keep_alive` | `30s` | How often the connection is checked when nothing else is sent. |
| `ca` | the system's CAs | With `mqtts://`, trust only the CA in this PEM, for an MQTT broker with a private CA: `file:/etc/openduct/ca.pem`. |
| `client_cert`, `client_key` | none | With `mqtts://`, a client certificate and its key, as PEM, as AWS IoT Core and many factory brokers ask for. |

A message larger than 16 MiB cannot be read. A refused login, a refused subscription, an MQTT broker certificate
that is not trusted, or a message too large stops the pipeline with the reason; these do not pass by trying again.

The session keeps its subscriptions. Removing a topic from `topics` does not end its subscription in a session
that already has it: start once with `clean_session: true`, or give a new `client_id`.

```yaml
from:
  mqtt:
    url: mqtts://mqtt.factory.example:8883
    topics: [factory/+/press/+/state]
    username: secret:MQTT_USER
    password: secret:MQTT_PASSWORD
```

Only one copy of a pipeline reading MQTT runs at a time: a second with the same `client_id` takes the session
over. The [machine-states example](../../examples/pipelines/machine-states) reads factory presses this way.

## To mqtt

Publishes each message to an MQTT broker, with QoS 1. A batch's progress is committed only once the MQTT broker has
acknowledged every message in it. The value is published as it is, with no headers (MQTT 3.1.1 has none).

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `mqtt://host:port` or `mqtts://host:port`, as for reading. |
| `topic` | required | The MQTT topic to publish to. `{key}` in it is replaced by the message's key: `devices/{key}/commands`. |
| `qos` | `1` | `1`, or `0` to send without waiting for acknowledgements (nothing is then known to be delivered). |
| `retain` | `false` | `true` asks the MQTT broker to keep the latest message on each topic for whoever subscribes next. |
| `client_id` | `openduct-<pipeline name>-<unique>` | Each copy of a pipeline has its own, so several can run at once. |
| `username`, `password`, `keep_alive`, `ca`, `client_cert`, `client_key` | | As for reading. |

A message with no key when `topic` has `{key}`, a key that would put `+` or `#` in the MQTT topic, or a message
larger than 16 MiB goes to `on_error.topic` with the reason.

```yaml
name: valve-commands
from:
  topic: valve-commands
to:
  mqtt:
    url: mqtts://mqtt.factory.example:8883
    topic: "factory/valves/{key}/set"
    username: secret:MQTT_USER
    password: secret:MQTT_PASSWORD
on_error:
  topic: valve-commands-refused
```
