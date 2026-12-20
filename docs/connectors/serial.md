# The `serial` connector

A device on a serial line: RS-232, or RS-485 through an adapter that switches the line's direction itself (most
USB adapters do). The port is a device file, such as `/dev/ttyUSB0`, `/dev/ttyS1` or a stable name under
`/dev/serial/by-id/`; on macOS, `/dev/cu.usbserial-...`. Serial ports are opened on Linux and macOS.

The pipeline opens the port alone: another program cannot open it while the pipeline runs. On Linux, the user
OpenDuct runs as needs the group that owns the port, often `dialout`.

In the studio, a serial port is a device on the server's own machine: a pipeline opens one only when OpenDuct is
started with `--allow-private-network`. On the command line (`openduct pipeline run`), it always may.

## The line

Both sides take the line's settings:

| Setting | Default | Meaning |
|---|---|---|
| `port` | required | The serial device, under `/dev`. |
| `baud` | `9600` | The speed, in bits a second: `9600`, `19200`, `115200`. |
| `data_bits` | `8` | `5`, `6`, `7` or `8`. |
| `parity` | `none` | `none`, `even` or `odd`. |
| `stop_bits` | `1` | `1` or `2`. |
| `flow_control` | `none` | `none`, `rts_cts` (hardware) or `xon_xoff` (software). |

And how the bytes on the line are cut into frames, one message each:

| Setting | Default | Meaning |
|---|---|---|
| `framing` | `line` | `line`: each frame ends with `delimiter`. `length`: each frame is `length` bytes. `gap`: a frame ends when the line has been quiet for `gap`. |
| `delimiter` | `\n` | With `line`: the 1 to 16 bytes that end a frame, which are not part of it. `"\r\n"`, `"\x03"`; the escapes `\n`, `\r`, `\t`, `\0`, `\\` and `\xHH` are read as the bytes they name. |
| `length` | required with `length` | The bytes in each frame, 1 to 65,536. |
| `gap` | `50ms` | With `gap`: how long the line stays quiet between frames, `1ms` to `10s`. USB adapters can hold bytes back for a few milliseconds, so keep it above that. |
| `encoding` | `text` | How a frame's bytes are a message's value: `text` (the bytes as they are), `base64` or `hex`. |

## From serial

Reads frames as they arrive. Each frame is one message: its bytes, or their base64 or hex, keyed by `device`, with
the port in the `serial-port` header. Unless the device sends JSON, give the pipeline `format: text` under `from:`,
as in the examples, so each value is read as text.

| Setting | Default | Meaning |
|---|---|---|
| `max_frame` | `65536` | The most bytes a frame may have, up to 1 MiB. A longer one is dropped, the log says how many bytes it had, and reading carries on with the next frame. |
| `device` | the port | The key of each message. |

A serial line keeps nothing: what a device sends while the pipeline is stopped is lost, and so is a frame that was
arriving when it stopped. A port that cannot be opened when the pipeline starts (not there, or permission denied)
stops it with the reason. A port lost while reading (a USB adapter pulled out) is opened again, with waits of half a
second, then 1, 2, 4 and 8 seconds; if it does not come back, the pipeline stops.

```yaml
name: scale-in
from:
  serial:
    port: /dev/serial/by-id/usb-FTDI_FT232R_USB_UART_A10K1234-if00-port0
    baud: 9600
    delimiter: "\r\n"
    device: scale-1
  format: text
map:
  grams: double(value.substring(2))
to:
  topic: weights
```

A device that sends binary frames with a pause between them:

```yaml
from:
  serial:
    port: /dev/ttyUSB1
    baud: 115200
    parity: even
    framing: gap
    gap: 20ms
    encoding: hex
  format: text
```

## To serial

Writes each message to the port: its value as it is (`text`), or decoded from base64 or hex. With `framing: line`
the delimiter follows each message; with `length`, a message must be exactly `length` bytes; with `gap`, the line is
left quiet for `gap` after each. A batch counts as stored once its bytes have left the port. If the port takes no
more within `timeout` (flow control holding it, say), the pipeline stops.

| Setting | Default | Meaning |
|---|---|---|
| `timeout` | `30s` | How long writing may wait for the port. |

`limits` keeps what is written within bounds: a field's range or allowed values, and how many messages a second,
minute or hour ([limits](../connectors.md#limits-on-what-reaches-a-device)). A message outside them goes to
`on_error.topic`.

A message that is not base64 or hex when `encoding` says it is, or not `length` bytes with `framing: length`, goes
to `on_error.topic` with the reason.

This writes to the device on the line. The person who builds the pipeline decides what is written, and to which
device.

```yaml
name: display-out
from:
  topic: display-lines
  format: text
to:
  serial:
    port: /dev/ttyUSB0
    baud: 19200
    delimiter: "\r\n"
```

For Modbus devices on a serial line, use the [`modbus`](modbus.md) connector with Modbus RTU.
