# The `bacnet` connector

A building automation device over BACnet/IP: an air handler's controller, a chiller, a meter, a room controller,
or a router in front of devices on an MS/TP line. OpenDuct speaks to one device per connector, on UDP, with the
confirmed services ReadProperty, ReadPropertyMultiple and WriteProperty.

## The device

Both sides take:

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `bacnet://host` or `bacnet://host:port`: the device, or the BACnet router in front of it. The port is 47808 if none is given. BACnet/IP is IPv4. |
| `device_instance` | none | The device's instance number, 0 to 4194302. When given, OpenDuct first asks the device for its own identifier and stops if another device answers, so a changed address never leads to the wrong device. |
| `network` | none | For a device behind a BACnet router: the number of the network it is on, 1 to 65534. |
| `address` | none | With `network`: the device's address on that network. An MS/TP station is a number from 0 to 255; a longer address is bytes in hex, `0x0a000007bac0`. |
| `local_port` | `0` (any free port) | The UDP port to send from. Devices answer the port a request came from; a few answer only 47808, which this sets when no other BACnet software on the machine uses it. |
| `timeout` | `3s` | How long the device has to answer each request. |

The device's identifier is read through device instance 4194303, which stands for whichever device answers; devices
from before BACnet protocol revision 4 do not know it. For those, leave out `device_instance`.

Who-Is and I-Am are not used: the device's address is given. Answers in segments are not taken (see below).

## From bacnet

Reads named properties on a schedule. Each read is one message: a JSON object of the values by name, keyed by
`device`.

| Setting | Default | Meaning |
|---|---|---|
| `read` | required | The values to read, each a name with its own settings (below). Up to 1,000. |
| `every` | `5s` | How often to read: `500ms`, `30s`, `5m`. |
| `changes_only` | `false` | `true` writes a reading only when a value differs from the last one written. |
| `device` | `host:port`, or `host:port/instance` | The key of each message, and its `bacnet-device` header. |

Each value in `read`:

| Setting | Default | Meaning |
|---|---|---|
| `object` | required | The object's type and instance: `analog-input:1`, `binary-output:3`, `multi-state-value:2`, `device:1201`. A proprietary type is its number: `130:5`. |
| `property` | `present-value` | The property: `present-value`, `status-flags`, `object-name`, `units`, `reliability`, `out-of-service`, `priority-array` and the other standard names (with `-` or `_`), or its number. |
| `index` | none | One element of an array property: `index: 0` is its length, `index: 8` the eighth element. |

```yaml
name: ahu-1
from:
  bacnet:
    url: bacnet://10.0.8.21
    device_instance: 1201
    every: 30s
    read:
      supply_temp: { object: analog-input:1 }
      supply_flags: { object: analog-input:1, property: status-flags }
      fan: { object: binary-output:2 }
      mode: { object: multi-state-value:1 }
      setpoint: { object: analog-value:3 }
to:
  topic: ahu-readings
```

That reads `{"supply_temp":21.5,"supply_flags":[false,true,false,false],"fan":1,"mode":3,"setpoint":20.0}`.

How values come out:

| BACnet type | In the message |
|---|---|
| real, double | a number; one that is not a number is `null` |
| unsigned, signed | a whole number |
| enumerated | its number: a binary object's present-value is `0` (inactive) or `1` (active) |
| boolean | `true` or `false` |
| character string | text (UTF-8, UCS-2, UCS-4 or ISO 8859-1); another character set is `null` |
| bit string | a list of `true` and `false`, first bit first: status flags are in-alarm, fault, overridden, out-of-service |
| octet string | hex |
| date, time | `"2026-12-08"`, `"13:05:07.25"`, with `*` for a part the device leaves open |
| object identifier | `"analog-input:1"` |
| null | `null` |
| several values (an array, a list) | a list of them |

Properties are asked for several at a time with ReadPropertyMultiple. If the device does not take that service,
each is read with ReadProperty instead, and the log says so. If an answer would be too long for one datagram,
fewer are asked for at a time. A single property whose value is too long for one datagram (a large device's
`object-list`, say) cannot be read whole, as answers in segments are not taken: read it an element at a time with
`index`.

A property the device refuses (an object or property it does not have, or reading it denied) stops the pipeline
with the device's reason. A device that is busy or does not answer in time, or a router that cannot reach the
network, is asked again, with waits of half a second, then 1, 2, 4 and 8 seconds; if it lasts longer, the pipeline
stops.

## To bacnet

Writes each message's fields to the properties named in `write:`, with WriteProperty. A message is a JSON object of
values by name; only the names in `write:` may be written.

| Setting | Default | Meaning |
|---|---|---|
| `write` | required | The properties a message may write, each a name with its own settings (below). |

`limits` keeps what is written within bounds: a field's range or allowed values, and how many messages a second,
minute or hour ([limits](../connectors.md#limits-on-what-reaches-a-device)). A message outside them goes to
`on_error.topic`.

Each entry in `write`:

| Setting | Default | Meaning |
|---|---|---|
| `object` | required | As for reading: `analog-value:3`. |
| `property` | `present-value` | As for reading. |
| `index` | none | One element of an array property. |
| `priority` | none | The command priority, from 1 (the highest) to 16 (the lowest). Without it, a commandable property is written at 16. |
| `type` | from the object, for a present-value | How the value is sent: `real`, `double`, `unsigned`, `signed`, `boolean`, `enumerated` or `text`. A present-value's type is known for analog (`real`), binary (`enumerated`), multi-state (`unsigned`), integer, positive integer, large analog and character string objects; any other property needs `type`. |

```yaml
name: setpoints-out
from:
  topic: hvac-setpoints
to:
  bacnet:
    url: bacnet://10.0.8.21
    device_instance: 1201
    write:
      setpoint: { object: analog-value:3, priority: 8 }
      fan: { object: binary-output:2, priority: 8 }
on_error:
  topic: hvac-setpoints-refused
```

The message `{"setpoint": 22.5, "fan": "active"}` writes 22.5 to `analog-value:3` and active to `binary-output:2`,
both at priority 8; `{"setpoint": null}` gives up the command at priority 8, so a lower priority (or the
relinquish default) takes over. An enumerated value is a number; `true` and `"active"` are taken as 1, and `false`
and `"inactive"` as 0, as a binary object has them. A message need not have every name.

Fields are written one at a time, in the order of `write:`. A message with a name `write:` does not have, or a value
of the wrong type, writes nothing and goes to `on_error.topic` with the reason. If the device refuses a write (write
access denied, a value out of range), the fields before it have been written; the message goes to `on_error.topic`
with the device's reason. A device that does not answer is asked again as above, and the pipeline stops if it never
does.

This writes to the device, which may switch or set equipment. The person who builds the pipeline decides what is
written, to which objects and at which priority. Only a pipeline's `to: bacnet:` writes to a BACnet device;
nothing else in OpenDuct does.
