# When I Work

[When I Work](https://wheniwork.com/): shifts listed - assigned and open - and added, with the workplace's users,
schedules, positions and time entries.

## Source

Written by hand from When I Work's API descriptions, read on 2026-12-19: "When I Work API Documentation" 1.0.0
(<https://apidocs.wheniwork.com/external/monolith/docs-master.json>, shown at
<https://apidocs.wheniwork.com/external/index.html>) and the Login Service's
(<https://apidocs.wheniwork.com/external/login/docs-master.json>). Labels and descriptions are our own words.

## Signing in

**A developer key with a user's email and password.** When I Work gives a developer key on request (its Help Center's
API services guide says how). The app trades the three for a token at `https://api.login.wheniwork.com/login`
(`W-Key` header, `{email, password}`) and sends it as `Authorization: Bearer`; it asks again when the token is no
longer taken. What the user may see and do is what that user may in When I Work: open shifts of every schedule and
unpublished shifts need a manager or supervisor.

A person who belongs to several workplaces also gives **the user id** of the workplace to act in (sent as
`W-UserId`); `GET /2/login` lists them.

## Actions

- **List shifts** (`list_shifts`): between `start` and `end` (now and three days on when empty). Open shifts come
  only with `include_open` (with the user's own schedules' shifts), `include_onlyopen` (only those) or
  `include_allopen` (every schedule's, with one of the other two); an open shift has `user_id` 0 and `is_open` true.
- **Create a shift** (`create_shift`): for a user, or open with `user_id` 0.
- **List users** (`list_users`), **List schedules** (`list_locations`), **List positions** (`list_positions`) and
  **List time entries** (`list_time_entries`).

## Limits

- No list is paged in the description; `list_shifts` takes a `limit`.
- When I Work limits requests over rolling windows and says only that going past them is answered 403; it advises
  webhooks over frequent large reads.
- The description does not say how long a token lasts: it is kept an hour and asked for again when refused.

## Not done

Changing, deleting, publishing and assigning shifts, taking an open shift, swaps and time off, clocking in and out,
users added or changed, payroll, shift breaks, and webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (2026-12-19): `tests/`, with made-up data in the shapes of the description's
schemas and examples - each action and a refusal in the description's own words. A recording starts
from a token already held, so the request for a token at the Login Service is not run by them.

```sh
openduct app check apps/when_i_work --bar 80
openduct app test apps/when_i_work
```
