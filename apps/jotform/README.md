# Jotform

Jotform forms and their submissions: each new submission, read with every answer by its question; the account's
forms, a form's questions, and the webhooks a form posts each submission to.

## Source

Written by hand from Jotform's API documentation (<https://api.jotform.com/docs/>, read 2026-12-04): the API
addresses (standard, EU and HIPAA), the API key, the shape of every answer (`responseCode`, `message`, `content`,
`resultSet`), and User Forms, Form Questions, Form Submissions, Submission, and a form's Webhooks (list, add, delete).
Labels are our own words.

## Signing in

- **API key**: in Jotform, **My Account > API > Create New Key** (a key that may change things, to add and remove
  webhooks). Sent in the `APIKEY` header.
- **Region**: `eu` for an account whose data is kept in the EU (`eu-api.jotform.com`), `hipaa` for a HIPAA account
  (`hipaa-api.jotform.com`); empty for the others (`api.jotform.com`).

Jotform's sign-in from another site is a pop-up of its JavaScript library, not OAuth 2.0 a server can use: an API
key it is.

## Actions

- **List a form's submissions** (`list_submissions`, the default): every page, each with `answers` - a list, in the
  order of the questions' ids, of each answer's question `id`, `name`, `label`, `type` and `value` (as text: a name
  or an address as Jotform prints it, ticked boxes joined by commas). Only those after a time (`after`, in the
  account's time zone, `2026-12-01 00:00:00`), or by a `filter` of Jotform's own (`{"id:gt":"..."}`,
  `{"status:ne":"DELETED"}`).
- **Read a submission** (`get_submission`): the same, and `raw_answers` as Jotform gave them.
- **List forms** (`list_forms`): with each one's id, title, status, address and submission counts.
- **List a form's questions** (`list_questions`): what the answers are keyed by.
- **List a form's webhooks**, **Add a webhook to a form**, **Remove a webhook from a form** (`list_webhooks`,
  `add_webhook`, `delete_webhook`): the addresses the form posts each new submission to. Jotform does not sign what
  it posts - give an address that carries a secret of its own, such as a workflow's address with `?token=`.

Answers, questions and webhooks come from Jotform as records keyed by number; they are listed in that number's
order (numbers of three digits after the others).

## Triggers

- **A new submission** (`new_submission`) of a form: checked every 5 minutes (as the workflow says), each new one a
  run with every answer, as List a form's submissions gives it. Each check reads the last two days' submissions and
  runs those not seen before; the first check notes what is there and runs nothing. For a run at once instead, add
  the workflow's address to the form's webhooks (a workflow's webhook trigger with a token).

## Not done

- Making and changing forms, questions and submissions, reports, folders, sub-users and files.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - submissions listed after a time, a
submission read (EU account), forms and questions listed, webhooks listed, added and removed, a key without access
refused, and a poll that runs one new submission.

```sh
openduct app check apps/jotform --bar 80
openduct app test apps/jotform
```
