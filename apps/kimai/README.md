# Kimai

[Kimai](https://www.kimai.org), the open-source time tracker, on your own server or Kimai Cloud: timesheets read by
month, customer and project, and marked as exported once they are billed.

## Source

Written by hand from Kimai's documentation, read on 2026-12-04: "Start using the Kimai API" (API tokens, the
`Authorization: Bearer` header, dates sent as HTML5 local date-times) and "Pagination" (`page`, `size` up to 500, the
`X-Page` and `X-Total-Pages` headers) at <https://www.kimai.org/documentation/>. Each installation describes its API
at `/api/doc`; the timesheets endpoint's parameters and fields given there were read in Kimai's source
(<https://github.com/kimai/kimai>: `src/API/TimesheetController.php`, `src/Entity/Timesheet.php`, `Project.php`,
`Customer.php`). Labels and descriptions are our own words.

## Signing in

Give your Kimai's address (`https://time.example.com`, or `https://<yours>.kimai.cloud`) and **an API token**: in
Kimai, your profile → **API** → create a token (not your password). To read everyone's timesheets, the token's user
needs the right to see other users' timesheets (`view_other_timesheet`); to mark them exported, the right to export.

## Actions

- **List timesheets** (`list_timesheets`): those started between two times (Kimai's local time, `2026-11-01T00:00:00`),
  everyone's or the token user's own, optionally one customer's or project's, billable or not, exported or not; each
  with its duration in seconds, rate, description, tags, user, activity and project - the project with its customer
  (name, number, company, currency). Every page, up to 5,000.
- **Mark a timesheet exported (or not)** (`toggle_exported`): switches the mark, as Kimai's own export does - a
  timesheet not yet exported becomes exported and locked against changes; an exported one goes back.

## Not done

- Starting, stopping and writing timesheets; customers, projects, activities and Kimai's own invoices.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a month's timesheets over two
pages, one marked exported, and a refusal in Kimai's words.

```sh
openduct app check apps/kimai --bar 80
openduct app test apps/kimai
```
