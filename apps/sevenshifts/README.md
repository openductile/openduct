# 7shifts

Restaurant staff schedules in [7shifts](https://www.7shifts.com/): shifts listed by week, read, added and changed,
with the team and their roles, and shifts as they change.

## Source

Written by hand from 7shifts' developer pages, read on 2026-12-04: <https://developers.7shifts.com/docs/authentication>
(access tokens for your own company; OAuth clients only for vetted partners),
<https://developers.7shifts.com/reference/authentication>, <https://developers.7shifts.com/reference/webhooks-introduction>,
and the reference pages for companies, shifts (`GET`, `POST`, `PUT /v2/company/{company_id}/shifts`, cursor in
`meta.cursor.next`), users and roles; refusals as `application/problem+json` (`title`, `detail`). Labels and
descriptions are our own words.

## Signing in

**An access token**: in 7shifts, **Company Settings** → **Developer Tools** → **Access Tokens** → **Create Access
Token**, named and with an active company admin as its technical contact. Give the company's id too: the **List
companies** action shows it. Requests use the API version the token was given in 7shifts. 7shifts gives OAuth clients
only to its vetted partners, so this app signs in with a token.

## Actions

- **List companies** (`list_companies`): the companies the token reaches, with their ids.
- **List shifts** (`list_shifts`): starting between two times (UTC), at a location, department or role, or for one
  person; drafts too if asked; sorted by start. 7shifts lists shifts on plans with scheduling (The Works and up).
- **Get a shift** (`get_shift`), **Add a shift** (`create_shift`: open for anyone when no person is given; a draft if
  asked) and **Change a shift** (`update_shift`).
- **List the team** (`list_users`): active people (or inactive), by location or part of a name, with preferred names.
- **List roles** (`list_roles`): Server, Line cook and the rest, with their ids.

## Triggers

- **A shift added or changed** (`shift_changed`): 7shifts is asked every 10 minutes for the shifts changed in the last
  day (deleted ones too); one not seen before, or changed since, starts a run with the shift. 7shifts' own webhooks
  come unauthenticated, with nothing to check them by, so the trigger asks instead.

## Not done

- Time punches, wages, departments and locations, availability, time off, sales and labour data, and 7shifts'
  webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up people and shifts - the company, next
week's shifts over two pages, one shift read, an open draft shift added and given to someone, the team and roles, a
refusal in 7shifts' words, and a moved shift found by the poll.

```sh
openduct app check apps/sevenshifts --bar 80
openduct app test apps/sevenshifts
```
