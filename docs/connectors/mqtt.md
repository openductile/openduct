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
| `version` | `3.1.1` | `3.1.1`, or `5` for MQTT 5 ([below](#mqtt-5)). |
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
acknowledged every message in it. The value is published as it is, with no headers (MQTT 3.1.1 has none; MQTT 5 sends them, [below](#mqtt-5)).

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `mqtt://host:port` or `mqtts://host:port`, as for reading. |
| `version` | `3.1.1` | `3.1.1`, or `5` for MQTT 5 ([below](#mqtt-5)). |
| `topic` | required | The MQTT topic to publish to. `{key}` in it is replaced by the message's key: `devices/{key}/commands`. |
| `qos` | `1` | `1`, or `0` to send without waiting for acknowledgements (nothing is then known to be delivered). |
| `retain` | `false` | `true` asks the MQTT broker to keep the latest message on each topic for whoever subscribes next. |
| `client_id` | `openduct-<pipeline name>-<unique>` | Each copy of a pipeline has its own, so several can run at once. |
| `username`, `password`, `keep_alive`, `ca`, `client_cert`, `client_key` | | As for reading. |

`limits` keeps what is written within bounds: a field's range or allowed values, and how many messages a second,
minute or hour ([limits](../connectors.md#limits-on-what-reaches-a-device)). A message outside them goes to
`on_error.topic`.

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

This writes to the devices subscribed to those MQTT topics. The person who builds the pipeline decides what is
written, and to which topics.

## MQTT 5

`version: 5` speaks MQTT 5 to the MQTT broker, on either side. Without it, the connector speaks MQTT 3.1.1, as
before. Everything above holds for both; MQTT 5 adds the following.

**Reading.** A message's MQTT 5 properties become headers, after `mqtt-topic`:

| Header | From |
|---|---|
| `mqtt-content-type` | the content type, such as `application/json` |
| `mqtt-response-topic` | the topic the sender wants an answer on |
| `mqtt-correlation-data` | the bytes the sender gave to match an answer to its request |
| `mqtt-message-expiry` | the seconds the message had left when it was read |
| the user property's own name | each user property, in the order sent; a name may come more than once |

The persistent session lasts `session_expiry` after the connection ends: what arrives for it in that time is
delivered when the pipeline starts again. An MQTT broker may keep it for less than asked; the log says so when it
does.

| Setting | Default | Meaning |
|---|---|---|
| `session_expiry` | `1d`; `0s` with `clean_session: true` | How long the MQTT broker keeps the session, and what arrives for it, after the connection ends. At most `49710d`. |

A shared subscription is written `$share/<group>/<filter>`, such as `$share/line-1/factory/+/state`: the MQTT
broker hands each message to one of the clients subscribed with that group. Pipelines that read the same group need
a `client_id` each. An MQTT broker that says it takes no shared subscriptions stops the pipeline, saying so.

**Writing.** A message's headers go out as MQTT 5 user properties, by the same names. Four headers set a property
instead: `mqtt-content-type`, `mqtt-response-topic`, `mqtt-correlation-data` and `mqtt-message-expiry` (a whole
number of seconds). `mqtt-topic` is not sent. So a message read from MQTT 5 is written with the properties it came
with. A header whose value is not UTF-8 text, or that holds a NUL, cannot be a user property: the message goes to
`on_error.topic` with the reason.

| Setting | Default | Meaning |
|---|---|---|
| `content_type` | none | The content type of every message, unless its `mqtt-content-type` header gives one. |
| `message_expiry` | none | How long the MQTT broker keeps each message for subscribers that have not had it yet: `5m`. Unless its `mqtt-message-expiry` header says. |
| `response_topic` | none | The topic each message names for an answer, unless its `mqtt-response-topic` header gives one. |

**Reason codes.** An MQTT 5 broker says why it refuses something, and the connector passes that on in words, with
the code and any reason the MQTT broker gave:

- A refused connection (a bad username or password, a client id not taken, not authorised) stops the pipeline;
  a busy or unavailable MQTT broker, or one over a rate or quota, is tried again.
- A refused subscription stops the pipeline, naming the topic filter.
- A message the MQTT broker refuses when it is written goes to `on_error.topic` with the reason, such as
  `the MQTT broker refused the message: not authorized (reason code 0x87)`.
- An MQTT broker that ends the connection says why. A busy or shutting-down MQTT broker, or a timeout, is
  connected to again; a session taken over by another client with the same `client_id`, or a protocol error,
  stops the pipeline.

Under MQTT 5, the connector keeps to the limits the MQTT broker states as it takes the connection: how many
messages may wait for acknowledgement, the largest packet (a larger message goes to `on_error.topic`), its keep
alive, and whether it takes QoS 1 and retained messages (if not, the pipeline stops and says which setting to
change). Topic aliases, extended authentication and QoS 2 are not used.

```yaml
from:
  mqtt:
    url: mqtts://mqtt.factory.example:8883
    version: 5
    topics: [$share/line-1/factory/+/press/+/state]
    client_id: line-1-reader-a
    session_expiry: 12h
    username: secret:MQTT_USER
    password: secret:MQTT_PASSWORD
```
