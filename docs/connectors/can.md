# The `can` connector

A CAN bus, through a Linux SocketCAN interface: `can0` for a CAN adapter the kernel knows, `vcan0` for a virtual
one. Classic frames (up to 8 bytes) and CAN FD frames (up to 64) both.

It needs Linux: elsewhere, a pipeline with `can` is refused with "CAN needs Linux (SocketCAN)". The interface is
set up outside OpenDuct, with its bit rate, by whoever runs the machine:

```sh
sudo ip link set can0 type can bitrate 500000
sudo ip link set up can0
```

In the studio, a CAN interface is a device on the server's own machine: a pipeline opens one only when OpenDuct is
started with `--allow-private-network`. On the command line (`openduct pipeline run`), it always may.

Ids are written as people write them: `0x123` is an 11-bit (standard) id; one above `0x7FF` is a 29-bit
(extended) one, such as `0x18fef100`. An extended id below `0x800` is written in quotes with eight digits,
`"0x00000123"`. In `ids`, an id and a mask (`"0x100/0x700"`) take every id that matches in the mask's bits.

## From can

Reads frames as they arrive. Each frame is one message, keyed by its id, with the interface in the `can-interface`
header:

```json
{"id":"0x0cf00400","data":"0000327017","extended":true,"signals":{"engine_speed":750,"load":50}}
```

`data` is the frame's bytes in hex; `extended`, `fd` (a CAN FD frame), `brs` (its data sent at the faster bit rate)
and `remote` (a remote frame, which asks for data and carries none) are there when true; `signals` holds the
signals decoded from it, when it has any.

| Setting | Default | Meaning |
|---|---|---|
| `interface` | required | The SocketCAN interface: `can0`, `vcan0`. |
| `ids` | every frame | The ids to read: `[0x123, 0x18fef100, "0x100/0x700"]`. The kernel passes on only these, and remote frames are then left out. |
| `signals` | none | Named signals to decode, each with its own settings (below). Up to 1,000. |

Each signal in `signals`, as a CAN database (DBC file) describes it:

| Setting | Default | Meaning |
|---|---|---|
| `id` | required | The id of the frame it is in. |
| `start` | required | The bit it starts at, 0 to 511. Bit `n` is bit `n % 8` of byte `n / 8`, 0 the least significant. |
| `length` | required | Its bits, 1 to 64. |
| `byte_order` | `little_endian` | `little_endian` (Intel): `start` is its least significant bit. `big_endian` (Motorola): `start` is its most significant bit, as a DBC file gives it. |
| `signed` | `false` | `true` for a two's-complement number. |
| `scale` | `1` | Multiply the raw number by this, exactly: `0.125`. |
| `offset` | `0` | Then add this: `-40`. |

```yaml
name: engine
from:
  can:
    interface: can0
    ids: [0x0cf00400, 0x18fef100]
    signals:
      engine_speed: { id: 0x0cf00400, start: 24, length: 16, scale: 0.125 }
      load: { id: 0x0cf00400, start: 16, length: 8 }
      coolant_temp: { id: 0x18fef100, start: 0, length: 8, offset: -40 }
to:
  topic: engine
```

A frame too short to hold a signal gives it as `null`. Floating-point signals and multiplexed signals are not
decoded: their frames still arrive with their data. Error frames are not read.

A CAN bus keeps nothing: what goes by while the pipeline is stopped is not read. An interface that is not there when
the pipeline starts stops it with the reason. One that fails while reading (taken down, say) is opened again, with
waits of half a second, then 1, 2, 4 and 8 seconds; if it does not come back, the pipeline stops.

## To can

Writes each message as one frame. A message is a frame as reading gives it: `{"id": "0x321", "data": "0102"}`, with
`extended`, `fd` and `brs` when wanted (`signals` is ignored, so a frame read can be written as it is). Data longer
than 8 bytes, or `fd: true`, makes a CAN FD frame: 0 to 8, 12, 16, 20, 24, 32, 48 or 64 bytes, on an interface set
up for CAN FD. Remote frames are not written.

| Setting | Default | Meaning |
|---|---|---|
| `interface` | required | The SocketCAN interface. |
| `ids` | any | The ids this pipeline may write. A message with another id is not written, and goes to `on_error.topic`. |
| `timeout` | `5s` | How long writing may wait while the interface's queue is full (nothing on the bus acknowledging frames, say). Longer, and the pipeline stops. |

`limits` keeps what is written within bounds: a field's range or allowed values, and how many messages a second,
minute or hour ([limits](../connectors.md#limits-on-what-reaches-a-device)). A message outside them goes to
`on_error.topic`.

```yaml
name: setpoints-to-bus
from:
  topic: drive-commands
to:
  can:
    interface: can0
    ids: [0x321]
on_error:
  topic: drive-commands-refused
```

A message that is not a frame (no id, data that is not hex, a length CAN FD does not have), has an id not in `ids`,
or that the interface refuses, goes to `on_error.topic` with the reason. A batch counts as stored once the kernel
has taken its frames; CAN itself tells the sender nothing more.

This writes frames onto the bus, to every device on it. The person who builds the pipeline decides what is
written, with which ids; `ids` keeps a pipeline to the ones it is meant to write.
