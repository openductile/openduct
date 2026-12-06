# The `servicenow` connector

## From servicenow

The records of one table of a ServiceNow instance (`incident`, `change_request`, `cmdb_ci_server`, a custom
`u_asset`) as they are created and updated, through the REST Table API. Nothing is installed in ServiceNow: an
integration user, or an OAuth application, is enough.

The pipeline asks on a schedule (`every`), in the order records were last updated (`sys_updated_on`, then
`sys_id`). Its position is the time and id of the last record stored, so a restart neither skips nor repeats a
record, even among records updated in the same second. A large backlog is read 1,000 records a call without
waiting. ServiceNow's API does not show deletions; a record deleted is not seen.

Each record is one message, keyed by table and id (`incident/9d385017c611228701d22104cc95c371`), with values as
ServiceNow keeps them (not display values, and references as plain `sys_id`s):

```json
{"op":"upsert","table":"incident","before":null,"after":{"sys_id":"9d385017c611228701d22104cc95c371","number":"INC0010023","short_description":"Press 7 stopped","priority":"1","sys_updated_on":"2026-11-15 09:46:40"}}
```

The `servicenow-table` header names the table.

| Setting | Default | Meaning |
|---|---|---|
| `instance` | required | The instance's address: `https://acme.service-now.com`. |
| `username`, `password` | none | An integration user, signed in with basic authentication: `secret:SN_USER`, `secret:SN_PASSWORD`. |
| `client_id`, `client_secret` | none | An OAuth application's id and secret: with `username` and `password`, OAuth's password grant; alone, the client credentials grant (where the instance allows it). |
| `table` | required | The table's name: `incident`, `u_asset`. |
| `fields` | every field | The fields to read: `[number, short_description, priority]` (`sys_id` and `sys_updated_on` are always read). |
| `query` | none | More of an encoded query, conditions only: `active=true^priority=1`. |
| `every` | `1m` | How often to ask (at least `5s`). |

Give `username` and `password`, or `client_id` and `client_secret`, or all four. A refused sign-in or a table that
is not there stops the pipeline with ServiceNow's reason; an OAuth token that has ended is got again once, and
`429` and `5xx` answers are tried again. Unless the instance is set otherwise, ServiceNow ignores a condition on
a field the table does not have, so try a `query` in the table's list view first.

```yaml
name: urgent-incidents-in
from:
  servicenow:
    instance: https://acme.service-now.com
    username: secret:SN_USER
    password: secret:SN_PASSWORD
    table: incident
    fields: [number, short_description, priority, assignment_group, state]
    query: priority=1
to:
  topic: urgent-incidents
```

## To servicenow

Writes each message as a record of one ServiceNow table, through the REST Table API. The message is the record:
a JSON object of its fields by name (`{"short_description": "Press 7 stopped", "urgency": "1"}`).

- `insert` (the default) creates a record for every message.
- `upsert` finds the record whose `match` field (`correlation_id`, `number`, a custom `u_order_id`) has the
  message's value, and changes it, or creates one: a message written again changes the same record.
- `update` changes the record each message's `sys_id` names.

A record ServiceNow refuses (a mandatory field missing, a data policy, a business rule stopping it) goes to
`on_error.topic` with ServiceNow's reason, and the rest are written. So does a message that is not a JSON object,
or that lacks the field it is matched by. A user not allowed to write the table (an ACL), or a table that is not
there, stops the pipeline.

| Setting | Default | Meaning |
|---|---|---|
| `instance`, `username`, `password`, `client_id`, `client_secret` | | As for reading. |
| `table` | required | The table's name: `incident`, `u_asset`. |
| `mode` | `insert` | `insert`, `upsert` or `update`. |
| `match` | required to upsert | The field records are found by. |

```yaml
name: alerts-out
from:
  topic: alerts
to:
  servicenow:
    instance: https://acme.service-now.com
    username: secret:SN_USER
    password: secret:SN_PASSWORD
    table: incident
    mode: upsert
    match: correlation_id
on_error:
  topic: alerts-refused
```

The [fault-tickets example](../../examples/pipelines/fault-tickets) opens an incident for each press stopped by a
fault.
