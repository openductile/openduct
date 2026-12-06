# Metabase

Saved questions in your own [Metabase](https://www.metabase.com): run one and get its rows - for a weekly email, a
report or a check - or look one up.

## Source

Written by hand from Metabase's OpenAPI description (<https://www.metabase.com/docs/latest/api.json>, read
2026-12-04), its [API keys](https://www.metabase.com/docs/latest/people-and-groups/api-keys) page and its API guide.
Labels and descriptions are our own words.

## Signing in

Metabase runs on your own server or in Metabase Cloud: each credential gives its address (such as
`https://metabase.example.com`), and the app reaches only that. An admin makes an API key under **Admin → Settings →
Authentication → API keys → Create API key**, in a group that may see the questions the workflows run; it is sent
as the `X-API-Key` header.

A Metabase on your own network is reached only when OpenDuct is started with `--allow-private-network`.

## Actions

- **Run a saved question** (`run_question`): runs it as saved, or with values for its filters (`parameters`, in
  Metabase's own form), and gives `columns` (their names), `rows` (each a list of values in the columns' order) and
  `row_count`. A question whose query fails fails the step with the database's error. `fresh` runs it again rather
  than give a cached result.
- **Look up a saved question** (`get_question`): its name, description, how it is shown and its collection.
- **List saved questions** (`list_questions`): every one the key may see, or only `mine`, `bookmarked` or `archived`.

## Triggers

None: Metabase sends no webhooks for questions. Run a question on a schedule instead.

## Not done

- Dashboards, collections, alerts and subscriptions, and questions asked without saving them (`/api/dataset`).
- Downloads as CSV or Excel files.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): made-up values in the shape Metabase's API description and guide
give.

```sh
openduct app check apps/metabase --bar 80
openduct app test apps/metabase
```
