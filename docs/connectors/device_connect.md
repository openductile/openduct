# The `device_connect` connector

Devices on Device Connect, Arm's open protocol for connecting devices, robots and AI agents
([github.com/arm/device-connect](https://github.com/arm/device-connect)), over NATS. A device runs Device Connect's
runtime with a driver of its own: the driver says which functions the device has (with their parameters) and which
events it sends. OpenDuct reads those events, or calls a function with each message.

Nothing of Device Connect is needed to build or run OpenDuct. The devices' side needs a NATS server, and Device
Connect's registry for agents to find devices, as its own server package sets them up.

The same devices can be offered to an [AI agent](../studio/ai-agents.md#devices-on-device-connect), which finds them
through the registry and calls their functions within the limits it is given, and called from a workflow's own
steps: [the `device_connect` step](#the-device_connect-step) calls one function on one device, as a fixed procedure.
A workflow can also start on a device's event: [the `device_connect` trigger](#the-device_connect-trigger).

## The NATS server

Both sides take:

| Setting | Default | Meaning |
|---|---|---|
| `url` | required | The NATS server: `nats://registry.lab:4222`, or `tls://` for TLS from the start. The port is 4222 if none is given. A server that asks for TLS gets it, but only when the address says `tls://` (or a `ca` is given). |
| `tenant` | `default` | Device Connect's tenant: the devices' subjects start `device-connect.<tenant>.` |
| `credentials` | none | A NATS `.creds` file's text (a user's JWT and NKey seed), as Device Connect's secure setup makes for each device and agent: `secret:lab-nats`, or `file:/etc/openduct/lab.creds` on the command line. |
| `nkey_seed` | none | A user's NKey seed (`SU...`), for a server that signs users in by NKey alone. |
| `token` | none | A token, for a server that takes one. |
| `username`, `password` | none | A user and password, together. |
| `ca` | the system's CAs | With TLS, trust only the CA in this PEM: `file:/etc/openduct/lab-ca.pem`. |
| `client_cert`, `client_key` | none | With TLS, a client certificate and its key, as PEM, where the server asks for one. |
| `timeout` | `10s` | How long connecting may take, and how long a call waits for its answer. 1s to 5m. |

At most one way to sign in is given; with none, OpenDuct connects without signing in (Device Connect's development
setup). Keys and passwords go in the workspace's credentials, never in the file ([secrets](../connectors.md#secrets)).
A NATS server on a private address (most labs and plants) is reached only when OpenDuct is started with
`--allow-private-network`, as for every connector.

## From device_connect

Reads the events devices send, and their heartbeats when asked. Each becomes one message: the event's parameters as
JSON, keyed by the device's id, with the device in the `device-connect-device` header and the event's name in
`device-connect-event` (`heartbeat` for a heartbeat).

| Setting | Default | Meaning |
|---|---|---|
| `devices` | every device | The devices to read, by id: `[sensor-001, sensor-002]`, or by the start of their ids: `[arm-*]`. |
| `events` | every event | The events to read, by the names the device gives them: `[objectDetected]`. |
| `heartbeats` | `false` | `true` reads each device's heartbeat too (`{"device_id": "sensor-001", "ts": 1765180800.5}`), sent every few seconds while it is up. |

```yaml
name: lab-events
from:
  device_connect:
    url: nats://registry.lab:4222
    tenant: lab-2
    credentials: secret:lab-nats
    devices: [cam-*]
    events: [objectDetected]
to:
  topic: lab-events
```

An event `objectDetected` from `cam-1` with `{"label": "cup", "confidence": 0.91}` arrives as that object, keyed
`cam-1`. Events sent while the pipeline is stopped are not read: NATS keeps nothing. A connection lost while reading
is made again, with waits of half a second, then 1, 2, 4 and 8 seconds; if the server does not come back, the
pipeline stops. A subscription the server's permissions do not allow stops the pipeline with the server's reason.

## To device_connect

Calls one function of a device with each message as the function's parameters, and waits for the device's answer
before the next message.

| Setting | Default | Meaning |
|---|---|---|
| `device` | required | The device's id: `arm-01`; or `{key}` for the device in each message's key. |
| `function` | required | The function to call: `move_to`. |
| `limits` | none | Bounds the parameters must be within, and how many calls may be made in a while ([limits](../connectors.md#limits-on-what-reaches-a-device)). |

```yaml
name: arm-moves
from:
  topic: arm-moves
to:
  device_connect:
    url: nats://registry.lab:4222
    tenant: lab-2
    credentials: secret:lab-nats
    device: arm-01
    function: move_to
    limits:
      fields:
        x: { min: 0, max: 0.6 }
        y: { min: -0.3, max: 0.3 }
      rate: 2/s
on_error:
  topic: arm-moves-refused
```

with messages such as `{"x": 0.4, "y": 0.1}`. These go to `on_error.topic`, with the reason:

- a message that is not a JSON object, or one outside its `limits`, before anything is sent;
- a key that is not a device's id, with `device: {key}`;
- an error the device answers with (`arm-01 answered with an error: Unknown method: fly (code -32601)`);
- a call to a device that is not listening (the NATS server says so at once);
- a call not answered within `timeout`. The device may have carried it out: it is **not** called again.

A connection lost after a call was sent is the same: that call is not repeated, and the next message is sent on a new
connection. A batch counts as stored once each of its messages has been answered or sent to `on_error.topic`.

This calls functions on devices: a robot arm moves, a liquid handler pipettes. The person who builds the pipeline
decides which function is called, on which device; `limits` keeps what is sent within bounds, on top of whatever the
device and its own safety system enforce.

## The `device_connect` step

A workflow's step that calls one function on one device and gives what the device answered: a morning check of each
instrument, a set point written every hour, a sample moved when a form is approved. It reaches the devices through a
`nats` credential, which holds the same settings as [the NATS server](#the-nats-server) above (`url`, `tenant`, and
how to sign in).

```yaml
- name: approve_move
  approval: { title: "Move arm-1 to x = {{ value.x }}?", approvers: [lab-lead@example.com] }
- name: if_approved
  if:
    when: "{{ steps.approve_move.approved }}"
    then:
      - name: move_arm
        device_connect:
          credential: lab-nats          # a nats credential
          device: arm-1                 # or "{{ item.device_id }}" in a loop
          function: move_to
          params: { x: "{{ value.x }}", y: 0.2 }
          limits: { fields: { x: { min: 0, max: 0.6 } }, rate: 1/s }
```

| Setting | What it is |
| --- | --- |
| `credential` | The `nats` credential that reaches the devices. |
| `device` | The device's id, written or worked out from a formula in `{{ }}`. |
| `function` | The function to call. |
| `params` | Its parameters: a record, its values formulas in `{{ }}` where they come from the run. |
| `limits` | Bounds on the parameters, and how many calls in a while, as [`limits` under `to:`](../connectors.md#limits-on-what-reaches-a-device). The rate counts the calls of every run of the workflow. |
| `timeout` | How long connecting, and the device's answer, may take: 1s to 5m, 10s if not said. |
| `sample` | The device's answer a test run gives in place of calling it, so the steps after it read a result as a real run gives one: any JSON, at most 64 KiB. A preview gives it too, for a function it does not call. |

Its result is `device`, `function` and `result`, what the device answered (`steps.move_arm.result`).

In the studio: **Call a device** among the steps. Choose the `nats` credential, then **list the devices**: the
registry's devices to choose from, each device's functions (those that only read are marked), and the chosen
function's parameters one field each. Where there is no registry, type the device's id and the function. Limits are
written in the workflow's file; the studio keeps them as they are.

What it calls:

- A function the device's driver labels as only reading (`direction: read`, and not `safety: critical`) is called
  whether the step names it as written or works it out from a formula.
- Any other function (one that changes the device, a safety-critical one, one with no labels, or any function of a
  device the registry does not describe) is called only when the step names it as written. A formula cannot choose
  it, so the data a run is given never decides which of a device's actions it takes.
- `limits` is checked before every call; a call outside it is not made, and the step fails saying why.
- A person's yes comes from an `approval` step placed before it, as above.

A preview reads the registry and calls only the functions that only read, showing the others with their parameters
(`not_sent`). A test run calls nothing, and still checks `limits`. With a `sample`, both give it as `result`.

A call not answered within `timeout`, or whose connection was lost after it was sent, may have been carried out: the
step's `retry` does not send it again, and its result says `error_kind: may_have_arrived`. Running the workflow again
from the failed run asks first. A call to a function that only reads is asked again, as is one no device was
listening for. A step that says a repeat does no harm (`retry: {after_may_have_arrived: true}`) is tried again
anyway: say it only of a function you know is safe to repeat, such as one that sets a value rather than moves by one.

## The `device_connect` trigger

A run for each event that devices send: an incubator's temperature alarm, a reading out of range, a plate reader's
run finished.

```yaml
trigger:
  device_connect:
    credential: lab-nats            # a nats credential
    devices: [incubator-*]          # by id, or the start of their ids then *; none: every device
    events: [temperature_alarm]     # by name; none: every event of the devices' own
steps:
  - name: tell
    email:
      credential: mail
      to: lab-lead@example.com
      subject: "{{ trigger.device }}: {{ value.celsius }} C"
      text: "{{ trigger.device }} sent {{ trigger.event }} at {{ trigger.at }}."
```

In the studio: **A device's event** among the triggers, with the credential, the devices and the events (**list the
devices** names the events they send).

Each run's `value` is what the event carries (a notification's `params`); `trigger.device` and `trigger.event` say
which device sent which event, and `trigger.at` when it was heard. Every node of a cluster listens, together as one
NATS queue group: the server gives each event to one of them, which writes it to the workflow's own topic, where it
runs as any other event and is kept in its history.

A node that stops first tells the server to send it no more and queues what it had already been sent; the other nodes
take the events after. NATS keeps nothing for a listener that is not there, though: an event sent while no node
listens (the whole studio restarting, a connection being made again after a failure) is not seen. A device whose events must not be missed can also be read
on a schedule, with a [`device_connect` step](#the-device_connect-step) that asks for its state.

## Why NATS, and not Zenoh or MQTT

Device Connect carries its messages over Zenoh, NATS or MQTT.

- **NATS** is what Device Connect's server package runs, with its registry, and what its secure setup signs devices
  and agents in to. Its protocol is a few text lines, and is spoken here without a library.
- **Zenoh** is Device Connect's way of working with no server at all (devices find each other by multicast). The Zenoh
  library would bring many dependencies of its own, as for [`ros2`](ros2.md#why-rosbridge).
- **MQTT**: at the version read (`84d24479`, 2026-09-15), a call over MQTT is never answered: the caller sends it
  wrapped with its reply address, and the device's side does not unwrap it. Device Connect's own tests leave MQTT out.
  Events over MQTT would work, and can be read with the [`mqtt`](mqtt.md) connector meanwhile: topic
  `device-connect/<tenant>/<device>/event/<name>`, the event's parameters under `params`.

## The Model Hardware Standard

Device Connect is one of the two parts the Model Hardware Standard (MHS) was made from. MHS itself, its devices'
descriptions and declared safety limits, is in a research preview and not published; it is not spoken here.
