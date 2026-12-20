# Stackby

Rows of [Stackby](https://stackby.com) tables listed, added and removed, a table's columns read, new workspaces,
stacks and tables made, and a workflow started for each new row.

Written by hand from Stackby's own API description - the one its page <https://stackby.com/api-docs/> shows ("Stackby
API - Complete Documentation", version 2.0.0, fetched 2026-11-28; proprietary, <https://stackby.com/terms>): only the
calls it marks **Developer API**, which take an API key. Only the API's facts are used here, in our own words.

**Read this first.** That description is the only reference Stackby publishes where it can be read without an
account, and it is thin: it gives a row's body as "any record", names no refusal for these calls, and does not say
how a row to change is named. Stackby also shows each account a developer reference of its own once signed in, which
could not be read for this app. So this app holds to the public description, and has **not been run against a live
Stackby**: try it with a key of your own before relying on it (`openduct app try apps/stackby list_rows
--credential-file ... --send`).

## Signing in

- **An API key** (a Stackby credential): your account's API key, sent in the `X-API-Key` header.

## Actions

- **List a table's rows** (`list_rows`): every page, 25 rows at a time.
- **Add a row** (`create_row`, the default): its fields by their columns' names.
- **Delete a row** (`delete_row`).
- **List a table's columns** (`list_columns`).
- **Add a table** (`create_table`), **Add a stack** (`create_stack`), **Add a workspace** (`create_workspace`).

A row comes as its id, its table's id, and `data`: its fields by their columns' names.

## Triggers

- **A new row** (`new_row`), asked every 5 minutes: each row added to a table.

## Not done

- Changing a row: the description gives the call (`PUT /api/v1/rowupdate/...`) and not how the row is named in it.
- Uploading files (multipart), and everything the description gives to a signed-in person rather than an API key
  (views, automations, dashboards, sharing).
- Webhooks: the description has none.
- What a refusal says: no refusal is described for these calls, so none of Stackby's words are recorded.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Stackby's description (`tests/`): what each request sends, answers of the described
shape (two pages of rows), a refusal by its status, and the poll.

```sh
openduct app check apps/stackby --bar 80
openduct app test apps/stackby
```
