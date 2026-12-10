# The `modbus` connector

## From modbus

Reads named values from a machine, meter or PLC over Modbus TCP, or over a serial line with Modbus RTU, on a
schedule. Each read is one message: a JSON object of the values by name, keyed by `device`.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `modbus://host:port` (port 502 if none is given), or `modbus-rtu:///dev/ttyUSB0` for a device on a serial line ([below](#modbus-rtu)). |
| `unit` | `1` | The unit (slave) id, 0 to 255; 1 to 247 on a serial line. Behind a gateway, the id of the device on its serial line. |
| `read` | required | The values to read, each a name with its own settings (below). |
| `every` | `5s` | How often to read: `500ms`, `5s`, `1m`. |
| `changes_only` | `false` | `true` writes a reading only when a value differs from the last one written. |
| `device` | `host:port/unit`, or `port/unit` | The key of each message, and its `modbus-device` header. |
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

## Modbus RTU

A device on a serial line (RS-232, or RS-485 through an adapter that switches direction itself) is read directly:
`url: modbus-rtu:///dev/ttyUSB0`, with the line's settings in `serial:`. Without `url`, `serial:` names the port
too. Everything above holds; requests and answers are Modbus RTU frames, each checked by its CRC.

| Setting in `serial` | Default | Meaning |
|---|---|---|
| `port` | from `url` | The serial device, when `url` is left out. |
| `baud` | `9600` | The speed, in bits a second. |
| `data_bits` | `8` | `5`, `6`, `7` or `8`. |
| `parity` | `even` | `none`, `even` or `odd`. Modbus RTU's own default is even; many devices are set to `none`. |
| `stop_bits` | `1` | `1` or `2`. |
| `flow_control` | `none` | `none`, `rts_cts` or `xon_xoff`. |

```yaml
from:
  modbus:
    url: modbus-rtu:///dev/ttyUSB0
    serial: { baud: 19200, parity: none }
    unit: 7
    every: 2s
    read:
      voltage: { table: input, address: 0, type: f32 }
      current: { table: input, address: 6, type: f32 }
```

One request is on the line at a time, with the quiet the standard asks for before each (3.5 characters' time). An
answer that fails its CRC, comes from another unit, or does not come within `timeout` is asked again, as other
failures that pass are; a port that cannot be opened is tried again the same way. The pipeline opens the port alone,
and in the studio only when OpenDuct is started with `--allow-private-network`, as for the
[`serial`](serial.md) connector. Unit 0 (broadcast) is refused: no device answers it.
