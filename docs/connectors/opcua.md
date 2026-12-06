# The `opcua` connector

## From opcua

Named values of a machine, PLC or SCADA server, read over OPC UA as they change. The pipeline subscribes to the
values and the server sends each change; each change is one message, keyed by `device`, so one machine's changes
stay in order:

```json
{"name":"temperature","node":"ns=2;s=Press7.Temperature","reading":81.4,"status":"Good","source_time":"2026-11-15T09:46:40.120Z","server_time":"2026-11-15T09:46:40.125Z"}
```

`reading` is the value: numbers as numbers (a float that is not a number as text), times in ISO 8601 UTC, text as
text, byte strings in base64, node ids and status codes as they are usually written, arrays as lists. A structure
is given by its type, not its fields. `status` is the server's word for the value (`Good`, `UncertainLastUsableValue`,
`BadSensorFailure`); `source_time` is when the machine took it. The `opcua-device` and `opcua-node` headers say
the same as the key and `node`. Every value is sent once when the pipeline starts.

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | `opc.tcp://host:port` (port 4840 if none is given), with the endpoint's path if it has one. |
| `read` | required | The values, each a name and a node id: `temperature: ns=2;s=Press7.Temperature`, `parts: ns=3;i=1001`. |
| `every` | `1s` | How often the server samples the values and sends changes (at least `100ms`). |
| `deadband` | none | A number that changes by less than this is not sent: `0.5`. Values that are not numbers are sent on every change. |
| `device` | `host:port` | The key of each message, and its `opcua-device` header. |
| `security` | `sign_and_encrypt` | `sign_and_encrypt`, `sign`, or `none` (no signing and no encryption: only on a network that is otherwise safe). |
| `policy` | `Basic256Sha256` | With `sign` or `sign_and_encrypt`: `Basic256Sha256`, `Aes128_Sha256_RsaOaep` or `Aes256_Sha256_RsaPss`. |
| `username`, `password` | anonymous | A user on the server: `secret:OPCUA_PASSWORD`. |
| `pki` | `opcua-pki` | The folder of certificates: OpenDuct's own (made on the first run, in `own` and `private`), the servers trusted (`trusted`), and the ones refused (`rejected`). |

A server's certificate is trusted only once it is in `<pki>/trusted`. The first time the pipeline connects to a
server, it puts the server's certificate in `<pki>/rejected` and stops, saying so: check it (with whoever runs the
server) and move it to `<pki>/trusted`. The server must trust OpenDuct's certificate, in `<pki>/own`, the same way.

The first connection must succeed: an address that cannot be reached, a certificate not trusted, a user or
password refused, or a node the server does not have stops the pipeline with the reason. After that, a connection
that drops is made again, with growing waits, and the subscription with it. If the pipeline cannot keep up with
the changes, the newest are left out and the log says how many.

```yaml
from:
  opcua:
    url: opc.tcp://10.0.4.21:4840
    device: press-07
    username: secret:OPCUA_USER
    password: secret:OPCUA_PASSWORD
    every: 500ms
    deadband: 0.5
    read:
      temperature: ns=2;s=Press7.Temperature
      pressure:    ns=2;s=Press7.Pressure
      running:     ns=2;s=Press7.Running
      parts:       ns=2;s=Press7.PartCount
```

The [oven-zones example](../../examples/pipelines/oven-zones) watches a curing oven's zones.
