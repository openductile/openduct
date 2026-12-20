# Google Sheets

Rows of a [Google Sheets](https://www.google.com/sheets/about/) spreadsheet: read, added and changed.

## Your OAuth client at Google (made by whoever adds the credential)

1. In the [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and turn on the
   **Google Sheets API**.
2. **APIs & Services → OAuth consent screen**: set it up (Internal, for your own Google Workspace; External
   otherwise), with the scope `https://www.googleapis.com/auth/spreadsheets`.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in the credential's form in OpenDuct (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret**: the credential's form asks for them.


## Connecting an account

Under Credentials, add a Google Sheets credential and **Connect**: sign in at Google and allow it. OpenDuct keeps the
token and renews it as it runs out.

## Actions

- **Add a row by column names** (`add_row_by_name`): a record of column names and values (`row`), put in the order
  of the sheet's header row; a column it does not name is left blank, and a name the sheet does not have is refused,
  naming it and the sheet's columns. A name matches its column exactly, else ignoring case and the spaces around it.
  A sheet with no header row gets one, of the record's names in the record's order (`made_header: true`). Its result
  has the `row_number` written. Moving a column in the sheet does not move a value under the wrong heading.
- **Update the row with this key, or add it** (`update_or_add_row`): as above, with `key_column` (such as `Email`):
  the first row whose cell in that column holds the record's value (ignoring case and spaces) gets the columns the
  record names, the others staying as they are; with none, the record is added. Its result: `row_number`, `updated`
  or `added`, and `matches` (how many rows held the key - the first is updated). It reads the whole sheet, then
  writes: two requests. Two runs at once can both find no row and both add one, as the sheet has no transactions -
  put `only_new` on the same key before this step when a form can be sent twice.
- **Add a row** (`add_row`): at the end of a sheet, its values in order, read as if typed.
- **Add rows** (`add_rows`): several at the end of a sheet in one request, each a list of its values. Tested with a
  recorded exchange only (added 2026-12-03).
- **Read rows** (`read_rows`): a range such as `Sheet1!A1:F100`, or a whole sheet. With `render: UNFORMATTED_VALUE`,
  numbers come as numbers rather than as the sheet shows them (added 2026-12-04, tested with a recorded exchange only).
- **Write over rows** (`set_rows`): a range, with a list of rows.
- **Clear rows** (`clear_range`): empties a range's values (its formatting stays), such as a tab rewritten each time.

A spreadsheet's id is the long part of its address: `docs.google.com/spreadsheets/d/<id>/edit`.

**Text that would run as a formula is written as plain text, by every action.** Read as typed, a cell that begins
with `=` is a formula the sheet runs when someone opens it: a visitor who types `=IMPORTXML(...)` or
`=HYPERLINK(...)` into a form's "Company" field would have it run in your sheet. So text starting with `=`, `@`, or
`+` or `-` when it is not an amount gets a `'` in front, which the sheet hides and which keeps the text as it is.
Numbers, amounts (`-12.50`, `+3%`) and dates are still read as typed (Google's `valueInputOption` `USER_ENTERED`,
read 2026-12-16). A workflow that writes a formula on purpose, such as `=SUM(B2:B31)`, gives that step
`formulas: true` - never for values from a form or from outside.

## Triggers

- **A new row** (`new_row`) and **A new or changed row** (`new_or_updated_row`), asked every 5 minutes: each row
  under the header row of a sheet, as a record of the header's names with its `row_number`. A row is known by its
  number: putting rows in above it, or taking rows out, makes those below it look changed. The first 5,000 rows.

## Tested

Run against a live test account on 2026-11-16 (a Google account): the sign-in worked, and a spreadsheet that does not
exist was refused in Google's words. Reading and writing rows, and the triggers, are tested against recorded exchanges
only. Adding by column names and updating by a key (added 2026-12-16) are tested against recorded exchanges only, from
Google's documented requests and answers (`spreadsheets.values` get, append and update, read 2026-12-16).

Recorded exchanges from Google's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
