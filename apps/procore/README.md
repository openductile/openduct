# Procore

Construction projects in [Procore](https://www.procore.com/): projects listed, RFIs (requests for information) listed,
read and created, and submittals listed with their due dates and who has the ball.

## Source

Written by hand from Procore's REST API reference, read on 2026-12-04 - Projects, Companies, RFIs and Submittals, as
<https://developers.procore.com/reference/rest/rfis> and its sibling pages show them:
`GET /rest/v1.0/projects` (with `company_id`), `GET /rest/v1.0/companies`, `GET` and `POST
/rest/v1.0/projects/{project_id}/rfis`, `GET .../rfis/{id}`, `GET /rest/v1.1/projects/{project_id}/submittals`; the
`Procore-Company-Id` header on every request but the companies'; pages in the `Link` header; refusals as
`{code, message, reason}`. The sign-in from <https://developers.procore.com/documentation/oauth-endpoints>. Labels and
descriptions are our own words.

## Signing in

**Sign in with Procore** (OAuth 2.0): in the Procore Developer Portal (<https://developers.procore.com/>), create an app,
add the callback address shown under **Settings → App sign-ins** as its redirect URI, and give its client id and
secret to this install. A company admin may need to install the app for the company in Procore's App Management. Once connected, the credential keeps
the id of the first company Procore lists for the user, and sends it as `Procore-Company-Id`. What the app may do is
what the signed-in user may do in Procore: creating an RFI needs RFI rights on the project (due dates and assignees,
admin rights).

## Actions

- **List projects** (`list_projects`): active ones (or `Inactive`, `All`), by words in the name.
- **List RFIs** (`list_rfis`): a project's RFIs by status (`open`, `closed`, `draft`), only overdue ones, or by words.
- **Get an RFI** (`get_rfi`): with its questions, RFI manager, assignees, who has the ball and its link.
- **Create an RFI** (`create_rfi`): subject, question, RFI manager (a user id), and if given assignees, due date,
  reference, who it came from, draft or private.
- **List submittals** (`list_submittals`): current revisions, sorted by due date, with status, the date needed on site,
  the responsible contractor and who has the ball; by words, a status id or a person with the ball.

## Triggers

None in the app: Procore's own webhooks are not done here. A workflow on a schedule lists what it needs.

## Not done

- Answering or closing RFIs, creating submittals, drawings, daily logs, change orders, budgets, documents and the
  sandbox sign-in (`login-sandbox.procore.com`).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up projects - projects over two pages, a
project's open RFIs, one RFI read, one created from an email, current submittals, and a refusal in Procore's words.

```sh
openduct app check apps/procore --bar 80
openduct app test apps/procore
```
