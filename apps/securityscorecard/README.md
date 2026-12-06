# SecurityScorecard

Security ratings from [SecurityScorecard](https://securityscorecard.com) - a vendor's score and grade looked up
before a contract is signed, the companies in a portfolio checked every week, an alert passed on when a score
drops.

Written by hand from SecurityScorecard's own API description, "SecurityScorecard API" 1.9.73 (OpenAPI 3.0), as its
reference serves it: <https://securityscorecard.readme.io/reference> (branch 1.7.37, fetched 2026-11-28). The
description names no licence, so labels and descriptions are our own words.

## Signing in

- **An API token** (`securityscorecard`): in SecurityScorecard, **Settings → API Access → Generate New Token**. It
  goes in the `Authorization` header as `Token <your token>`, as the description says. A token does not run out;
  making a new one revokes the one before.

## Actions

- Companies: **Look up a company's score** (`get_company`, the default), **List a company's factor scores**
  (`list_company_factors`), **List a company's past scores** (`list_company_score_history`), **Look up a
  company's active findings** (`get_active_issues`), **List a company's findings of one kind**
  (`list_company_issues`), **List kinds of finding** (`list_issue_types`), **Look up an industry's score**
  (`get_industry_score`).
- Portfolios: **List portfolios** (`list_portfolios`), **Make a portfolio** (`create_portfolio`), **Change a
  portfolio** (`update_portfolio`), **Delete a portfolio** (`delete_portfolio`), **List a portfolio's companies**
  (`list_portfolio_companies`), **Add a company to a portfolio** (`add_company_to_portfolio`), **Remove a company
  from a portfolio** (`remove_company_from_portfolio`).
- Reports: **Ask for a company's summary report** (`create_summary_report`), **List recent reports**
  (`list_recent_reports`).
- Alerts: **List alerts** (`list_notifications`).

A company is named by its main domain (`example.com`).

## Triggers

- **A new alert** (`new_alert`): asks for a person's alerts every 15 minutes and starts a run for each one not seen
  before.

## Not done

- Setting up alert rules, the other kinds of report and downloading a report's file.
- Tags, custom scorecards, action plans, compliance frameworks, vendor detection, the footprint (domains and IP
  addresses) and invitations.
- The pages of a long list: the description shows no way to the next page for the lists here, so each gives what
  one request answers.
- A trigger from deliveries SecurityScorecard sends: the description names none; the poll asks instead.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the description's schemas (`tests/`), with made-up companies on reserved domains. The
description gives the shape of a refusal (`error.message`, `error.statusCode`) but no example of its words; the recorded
refusal uses the description's own word for that answer ("Unauthorized").

```sh
openduct app check apps/securityscorecard
openduct app test apps/securityscorecard
```
