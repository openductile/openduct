# Teachable

An online school on [Teachable](https://teachable.com): its courses, students (found, added and enrolled), sales
transactions, and a run for each enrolment, sale, completed course or other event its webhooks send.

## Source

Written by hand from Teachable's API reference (<https://docs.teachable.com/reference>, the OpenAPI of each endpoint,
read 2026-12-04) and its guides: Quickstart (the `apiKey` header), Pagination (`page`, `per` and the `meta` record),
and Webhooks ("Webhook events and data": a JSON list of events, each `{type, id, created, hook_event_id, object}`).
Labels and descriptions are our own words.

## Signing in

**An API key**: in the school admin, **Settings** → **API** → **Create API Key** (the Growth plan and up). For the
trigger, add a **webhook token**: any long random text you choose.

## Actions

- **List courses** (`list_courses`): by name, or only published ones, every page.
- **Find students** (`find_users`): one by email, or all (every page, up to 2,000).
- **Get a student** (`get_user`): name, email, role, tags and each course with its enrolment date, whether still
  enrolled, completion date and percent done.
- **Add a student** (`create_user`): email, name, an optional password, and a signup source (`src`), which can hold
  an id from another system.
- **Enrol a student in a course** (`enroll`).
- **List sales transactions** (`list_transactions`): between two times, for a course or a user, refunded or not;
  amounts in cents. Teachable says new ones can take two minutes to show.

## Triggers

- **A school event** (`school_event`): each event a Teachable webhook sends - `Enrollment.created`,
  `Enrollment.completed`, `Sale.created`, `Transaction.created`, `User.created` and the others Teachable lists - one
  run each, `{type, id, created, hook_event_id, object}`; `events` keeps only those named. Teachable signs nothing: in
  **Settings** → **Webhooks** → **New webhook**, give the workflow's address followed by `?token=` and the
  credential's webhook token; a delivery without it is refused. One webhook for each event wanted.

## Not done

- Lectures, quizzes, progress, pricing plans, unenrolling, updating a user, and the OAuth API for a student's own
  data.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - courses over two pages, a student
found by email, one read, one added, one enrolled, November's transactions, a course not found, and a webhook delivery
with and without its token.

```sh
openduct app check apps/teachable --bar 80
openduct app test apps/teachable
```
