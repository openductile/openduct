# Quickbase

Records of [Quickbase](https://www.quickbase.com) tables - found, added, changed and removed - and an app's tables,
fields and reports.

Written by hand from Quickbase's own API description (Quickbase RESTful JSON API 1.0.0, OpenAPI 3.0.1), as its
developer portal carries it: <https://developer.quickbase.com> (the portal's api-docs 0.1.722, fetched 2026-11-28).
The description states no licence, so the labels and descriptions are our own words.

## Signing in

- **A user token** (`quickbase`): in Quickbase, your name at the top right, **My preferences**, **Manage my user
  tokens**: make one and assign it to the apps the workflows use. It is sent as `Authorization: QB-USER-TOKEN`.
  The **address** is your Quickbase realm, such as `example.quickbase.com` (sent as `QB-Realm-Hostname`).

## Fields are named by their ids

Quickbase reads and writes a record as its fields by id, each with a value: `{"6": {value: Ann}, "7": {value: 10}}`.
**List a table's fields** gives each field's id and label; field 3 is the record's own id (Record ID#) unless the
table has another key field. Queries are Quickbase's: `{6.CT.'hello'}` (field 6 contains hello), `{3.EX.'12'}`
(record 12).

## Actions

- **Find records** (`query_records`, the default): those a query holds for, the fields and order asked for, every
  page.
- **Add or change records** (`upsert_records`): added, or changed where the key field (or `merge_field_id`) matches.
  When only some could be taken, the answer's `metadata.lineErrors` says which and why, and the step goes on.
- **Delete records** (`delete_records`): those a query holds for.
- **List records changed since a time** (`list_changes`).
- **Reports**: run one (`run_report`), list them (`list_reports`), look one up (`get_report`).
- **Tables and fields**: `list_tables`, `get_table`, `list_fields`, `get_field`; the app itself (`get_app`).

## Triggers

- **A new record** (`new_record`) and **A record added, changed or removed** (`record_changed`): the table is asked
  every 5 minutes what changed since the poll before (with two minutes over, so nothing is passed by). A run gets
  the record's id, the time and the kind of change; **Find records** with `{3.EX.'<id>'}` reads the record itself.

## Not done

- Quickbase's own webhooks: they are made in an app's settings and carry no signature; a plain webhook trigger takes
  them.
- Files in a record (download, delete), formulas run on a record, users, groups, roles, trustees and tokens.
- Making and changing apps, tables, fields and relationships; solutions (QBL); audit logs and analytics.
- Sign-in with a temporary token or an SSO token.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API description with made-up values (`tests/`): each action, a query over two pages,
records taken in part (207), a refusal in Quickbase's words (400), and both triggers.

```sh
openduct app check apps/quickbase --bar 80
openduct app test apps/quickbase
```
