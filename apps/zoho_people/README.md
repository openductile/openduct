# Zoho People

Time off in [Zoho People](https://www.zoho.com/people/): leave requests found by dates, person, type and status,
read, added and cancelled, and a run for each new leave request or change of its status.

## Source

Written by hand from Zoho People's API pages, read on 2026-12-04: OAuth
(<https://www.zoho.com/people/api/oauth.html>, `oauth-steps.html`, `scopes.html`), Get Records API (V2)
(<https://www.zoho.com/people/api/get-records-v2.html>), Get Leave Record by ID (`get_record._byID.html`), Cancel Leave
(`cancel-leave.html`), Add Leave (`add-leave.html`) and the error codes (`error-codes.html`); data centres from
<https://www.zoho.com/developer/oauth/multi-dc-support.html>. Labels and descriptions are our own words.

## Signing in

**Sign in with Zoho**, choosing the data centre your Zoho account is in (United States zoho.com, Europe zoho.eu, India
zoho.in, Australia zoho.com.au, Japan zoho.jp, Canada zohocloud.ca). Whoever adds the credential registers a client in
the [Zoho API Console](https://api-console.zoho.com) (a server-based application, with the redirect address shown in
the credential's form) and types its client ID and secret into the credential; the
scopes asked for are `ZOHOPEOPLE.leave.ALL` and `ZOHOPEOPLE.forms.READ`. What a person may see and do is what their Zoho
People role allows: an admin or HR manager sees everyone's leave.

## Actions

- **Find leave requests** (`find_leave`): those whose dates fall between two dates, by status (APPROVED, PENDING,
  CANCELLED, REJECTED), people and leave types; everyone's you may see, or only yours or your team's; up to 2,000.
  Dates are asked for and given as `2026-12-21`.
- **Get a leave request** (`get_leave`).
- **Add a leave request** (`add_leave`): whole days, in your account's date format (such as `07-Jan-2027`).
- **Cancel a leave request** (`cancel_leave`), with a reason.

## Triggers

- **A new leave request, or a change of its status** (`leave_request`), asked every 10 minutes: the requests from a
  week ago to a year ahead are read, and each new one, or one whose status changed (approved, cancelled, rejected),
  starts a run. Zoho People's own webhooks send fields an admin picks, in a format of their own, unsigned, so they
  are not used. The first poll notes the requests there and runs nothing.

## Not done

- Approving or rejecting leave, leave types and balances, attendance, timesheets, and other forms.
- Hour-based leave when adding (Add a leave request takes whole days).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - December's approved and pending
leave, an empty month, a request read, added and cancelled, a refusal in Zoho People's words (over the allowed limit),
and the trigger's first poll, a request approved since, and a new request.

```sh
openduct app check apps/zoho_people --bar 80
openduct app test apps/zoho_people
```
