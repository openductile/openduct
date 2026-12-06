# The `modbus` connector

## From modbus

Reads named values from a machine, meter or PLC over Modbus TCP on a schedule. Each read is one message: a JSON
object of the values by name, keyed by `device`. A device that speaks Modbus RTU over a serial line is read through
a Modbus TCP gateway.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `modbus://host:port` (port 502 if none is given). |
| `unit` | `1` | The unit (slave) id, 0 to 255. Behind a gateway, the id of the device on its serial line. |
| `read` | required | The values to read, each a name with its own settings (below). |
| `every` | `5s` | How often to read: `500ms`, `5s`, `1m`. |
| `changes_only` | `false` | `true` writes a reading only when a value differs from the last one written. |
| `device` | `host:port/unit` | The key of each message, and its `modbus-device` header. |
| `word_order` | `big` | `big` (high word first, as the standard has it) or `little`, for values in two or four registers. |
| `timeout` | `3s` | How long the device has to answer. |

Each value in `read`:

| Setting | Default | Meaning |
|---|---|---|
| `table` | `holding` | `holding` or `input` registers, or `coil` or `discrete` inputs (single bits). |
| `address` | required | The address in the request, from 0. A register documented as `40101` is usually holding register `100`. |
| `type` | `u16`; `bool` for coils and discrete inputs | `u16`, `i16`, `u32`, `i32`, `f32` (two registers), `u64`, `i64`, `f64` (four), or `bool`. |
| `bit` | none | For one bit (0 to 15) of a register, as a `bool`: a status word's flags. |
| `scale` | none | Multiply by this, exactly: `0.1` for a value in tenths. |

```yaml
from:
  modbus:
    url: modbus://10.0.4.20:502
    device: press-07
    every: 5s
    changes_only: true
    read:
      temperature: { address: 100, type: i16, scale: 0.1 }
      pressure:    { address: 101, type: f32 }
      door_open:   { address: 103, bit: 3 }
      parts:       { table: input, address: 20, type: u32 }
      running:     { table: coil, address: 3 }
```

That reads `{"temperature":21.5,"pressure":4.25,"door_open":true,"parts":123456,"running":true}`. Values next to
each other in a table are read in one request (up to 125 registers or 2,000 bits); addresses in between are never
read, as a device refuses an address it does not have. A float that is not a number is `null`.

A refused read (an address the device does not have, for example) or an answer that is not Modbus stops the
pipeline with the reason. A busy device, a gateway that cannot reach its device, a timeout or a dropped
connection is asked again, as other failures that pass are. The
[energy-meter example](../../examples/pipelines/energy-meter) reads a panel's meter.
