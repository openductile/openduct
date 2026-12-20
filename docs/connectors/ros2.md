# The `ros2` connector

ROS 2 topics, through rosbridge: the `rosbridge_server` package, run beside a robot's nodes, speaks the rosbridge
protocol (version 2), JSON over a WebSocket. OpenDuct is a rosbridge client. It subscribes to topics and receives
their messages, or advertises a topic and publishes messages on it. rosbridge turns each ROS message into a JSON
object with the fields of its type, and back.

Nothing of ROS is needed to build or run OpenDuct. The robot's side needs rosbridge, started the usual way:

```sh
ros2 launch rosbridge_server rosbridge_websocket_launch.xml
```

It listens on port 9090.

## rosbridge

Both sides take:

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | rosbridge's address: `ws://robot-7:9090`, or `wss://` for rosbridge behind TLS. The port is 9090 if none is given; a path may follow (`ws://gateway/rosbridge`). |
| `timeout` | `10s` | How long connecting may take, and how long a message may wait to be written. 1s to 2m. |
| `ca` | the system's CAs | With `wss://`, trust only the CA in this PEM, for a rosbridge with a private CA: `file:/etc/openduct/robot-ca.pem`. |
| `client_cert`, `client_key` | none | With `wss://`, a client certificate and its key, as PEM, where whatever serves the TLS asks for one. |

rosbridge has no password of its own. Its optional authentication (rosauth) is not supported: where rosbridge is
reachable from more than the robot's own network, put it behind TLS with client certificates, or a VPN. In the
studio, rosbridge on a private address (most robots) is reached only when OpenDuct is started with
`--allow-private-network`, as for every connector ([connectors](../connectors.md)).

Topic names are written as ROS 2 writes them, `/odom` or `/robot_7/battery_state`. Types are written in full,
`sensor_msgs/msg/BatteryState`, or without `msg`, `sensor_msgs/BatteryState`.

## From ros2

Subscribes to each topic named, with its type, and makes each message rosbridge sends one message: the ROS message
as JSON, keyed by its topic, with the topic in the `ros2-topic` header and its type in `ros2-type`.

| Setting | Default | Meaning |
|---|---|---|
| `topics` | required | The topics to read, each with its type: `/odom: nav_msgs/msg/Odometry`. At most 100. |
| `throttle` | none | The least time between two messages on a topic: `500ms`. rosbridge sends no oftener than this, and does not send the messages in between. |
| `max_message` | `4194304` (4 MiB) | The longest message taken, in bytes, from 1024 to 67108864 (64 MiB). A longer one (a camera image, a point cloud) is read past, dropped and logged. |

```yaml
name: robot-7-state
from:
  ros2:
    url: ws://robot-7:9090
    topics:
      /battery_state: sensor_msgs/msg/BatteryState
      /odom: nav_msgs/msg/Odometry
    throttle: 500ms
to:
  topic: robot-7-state
```

A message from `/battery_state` arrives as (some of its fields left out here):

```json
{"header":{"stamp":{"sec":1765180800,"nanosec":0},"frame_id":""},"voltage":24.1,"percentage":0.82}
```

The fields are in the order rosbridge gives them. Byte arrays (`uint8[]`) arrive as base64 text, as rosbridge sends
them.

ROS topics keep nothing: what is published while the pipeline is stopped is not read. rosbridge not answering
when the pipeline starts stops it with the reason. A connection lost while reading is made again, and the topics
subscribed to again, with waits of half a second, then 1, 2, 4 and 8 seconds; if rosbridge does not come back, the
pipeline stops.

rosbridge does not answer a subscription. A topic named wrongly, or with the wrong type, brings no messages, and
rosbridge's own log says why. (A server that answers with a `status` message at level `error`, as the protocol's
first description had servers do, is heard: a subscription it refuses stops the pipeline with its reason.)

## To ros2

Advertises one topic, with its type, and publishes each message on it. A message is a JSON object with the fields
of the type, as reading gives them:

| Setting | Default | Meaning |
|---|---|---|
| `topic` | required | The topic to publish on: `/cmd_vel`. |
| `type` | required | Its message type: `geometry_msgs/msg/Twist`. |

`limits` keeps what is written within bounds: a field's range or allowed values, and how many messages a second,
minute or hour ([limits](../connectors.md#limits-on-what-reaches-a-device)). A message outside them goes to
`on_error.topic`.

```yaml
name: robot-7-moves
from:
  topic: robot-7-moves
to:
  ros2:
    url: ws://robot-7:9090
    topic: /cmd_vel
    type: geometry_msgs/msg/Twist
on_error:
  topic: robot-7-moves-refused
```

with messages such as:

```json
{"linear":{"x":0.2,"y":0,"z":0},"angular":{"x":0,"y":0,"z":0.1}}
```

A message that is not a JSON object goes to `on_error.topic` with the reason. rosbridge fills the fields a message
leaves out with their defaults, and a `header.stamp` left out with the robot's current time. It acknowledges
nothing: a batch counts as stored once its messages are written to the connection, and a message rosbridge cannot
make into the type (a field of the wrong kind, say) is dropped there, with the reason in rosbridge's log. A
connection lost while writing is made again, as for reading, and the message written on the new one. When the
pipeline stops, the topic is unadvertised.

This publishes to the robot: every node subscribed to the topic acts on what is written, and on `/cmd_vel`, say,
the robot moves. The person who builds the pipeline decides what is written, and to which topic.

## Why rosbridge

ROS 2 nodes talk to each other through a middleware: DDS by default, or Zenoh. OpenDuct could join that directly.
It goes through rosbridge instead, for these reasons:

- **Types.** On DDS and on Zenoh, a message is a binary CDR encoding with no field names in it. Turning it into
  JSON needs the definition of its type, and of every type inside it, and these come from the robot's ROS install
  (its `.msg` files, or code generated from them). rosbridge runs where they are, so OpenDuct receives the fields
  by name for any type, the robot's own included, with nothing of ROS on OpenDuct's side.
- **DDS.** A pure-Rust DDS implementation exists (RustDDS). Joining a DDS domain also means RTPS discovery, which
  works by multicast on the robot's network, a domain id, and QoS settings that have to match each publisher's. A
  rosbridge connection is one TCP connection, to one address, which also passes through routers and TLS.
- **Zenoh.** ROS 2's Zenoh middleware (`rmw_zenoh`) carries the same CDR messages, so the types are still needed.
  The Zenoh library would also bring many dependencies of its own.

What rosbridge costs: it has to run on the robot's side, and every message is converted to JSON and back there.
Large messages (images, point clouds) grow when written as JSON; `max_message` says how large one may be. ROS
services and actions, which rosbridge also offers, are not used.
