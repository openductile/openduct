# Hasura

Your own [Hasura](https://hasura.io) GraphQL Engine: GraphQL queries and changes run, SQL run on its database, and a
run for each row added, changed or deleted in a table, as its event trigger sends it. The app talks to your Hasura at
the address you give.

## Source

Written by hand from Hasura GraphQL Engine's API reference, read on 2026-12-04:
<https://hasura.io/docs/2.0/api-reference/graphql-api/index/> (`POST /v1/graphql`, which answers 200 with `errors`
when it refuses), <https://hasura.io/docs/2.0/api-reference/schema-api/run-sql/> (`POST /v2/query`, `run_sql`),
<https://hasura.io/docs/2.0/api-reference/metadata-api/event-triggers/> (`pg_create_event_trigger`,
`pg_delete_event_trigger`) and <https://hasura.io/docs/2.0/event-triggers/payload/> (what a delivery holds); the
`X-Hasura-Admin-Secret` header. Labels and descriptions are our own words.

## Signing in

**Your Hasura's address and its admin secret**: the address the GraphQL Engine is reached at (such as
`https://hasura.shop.example`), and its admin secret (`HASURA_GRAPHQL_ADMIN_SECRET`). It is sent in the
`X-Hasura-Admin-Secret` header. Hasura Cloud and Hasura on your own servers (v2) are signed in to the same way.

## Actions

- **Run a GraphQL query or change** (`run_graphql`): a query or mutation with its variables, as the admin or as a role
  (`X-Hasura-Role`, with that role's permissions); the answer under `data`. Hasura's own refusals (`errors`) are
  passed on, though it answers 200.
- **Run SQL** (`run_sql`): on a connected database (`default` when not named), read only unless `may_change` is on;
  `result` is the column names, then each row (values as text).

## Triggers

- **A row added, changed or deleted** (`change`): for a table (and its schema and database), all or some of insert,
  update and delete. A run gets `id`, `created_at`, `table` (`schema`, `name`), `trigger.name`, and `event`: `op`
  (`INSERT`, `UPDATE`, `DELETE`), `data.old` and `data.new` (the row before and after, every column),
  `session_variables`. Turning the workflow on adds an event trigger (named `openduct_<table>` unless named) that
  sends to the workflow's address with an `X-OpenDuct-Token` header holding its secret - deliveries without it are
  refused - and turning it off removes it. A second workflow on the same table needs a trigger name of its own.

## Not done

- Remote schemas, actions, permissions, cron triggers, and the rest of the metadata API.
- Hasura DDN (v3): its API and events differ.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a GraphQL query with a variable, a
GraphQL query Hasura refuses, a read-only SQL count, a wrong admin secret, and the trigger: an event trigger added and
removed, an order's change delivered and run, and a delivery without the secret refused.

```sh
openduct app check apps/hasura --bar 80
openduct app test apps/hasura
```
