# Smartsheet

[Smartsheet](https://www.smartsheet.com), the work-management spreadsheet: sheets and their columns, rows read,
added and changed by column title, and rows added or changed as a trigger.

## Source

Written by hand from Smartsheet's API reference, <https://developers.smartsheet.com/api/smartsheet>, read on
2026-12-04: Base URL (the US, Europe and Australia regions), Authentication, OAuth, List sheets, Get sheet, List
columns, Get row, Add rows, Update rows and Error Codes. Labels and descriptions are our own words.

## Signing in

- **An API access token** (`smartsheet`; `smartsheet_eu` for Smartsheet Regions Europe, `smartsheet_au` for
  Australia): Smartsheet's *Account → Apps & Integrations → API Access*. The token reaches what its person may.
- **Sign in with Smartsheet** (`smartsheet_oauth`, US): whoever adds the credential registers an app in Smartsheet's
  Developer Tools with the callback address shown in the credential's form as its redirect URL, and types its client
  id and secret into the credential. It asks for `READ_SHEETS` and `WRITE_SHEETS`.

## Actions

- **List sheets** (`list_sheets`) and **List columns** (`list_columns`).
- **List rows** (`list_rows`): all, or those changed since a time; up to 5,000. Each row's `cells` are
  `{column, value, display}`, the column named by its title.
- **Get a row** (`get_row`), the same way.
- **Add a row** (`add_row`) and **Change a row** (`update_row`): `values` by column title, such as
  `{Task: Order labels, Status: Open}`. The action first reads the sheet's columns to find their ids; titles the sheet
  does not have are left out.

## Triggers

- **A row added or changed** (`row_changed`): rows changed in the day before each poll, every 5 minutes; a row runs
  again each time its `modifiedAt` changes. The first poll notes what is there and runs nothing. (Smartsheet's
  webhooks need a verification answer and a shared secret Smartsheet itself makes; the trigger asks instead.)

## Not done

Making sheets and columns, deleting rows, attachments, discussions and comments, reports, dashboards, workspaces,
the Gov region and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, the trigger and a
refusal.

```sh
openduct app check apps/smartsheet --bar 80
openduct app test apps/smartsheet
```
