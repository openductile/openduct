# SonarQube

Code quality from [SonarQube](https://www.sonarsource.com/products/sonarqube/) - a SonarQube Server of your own or
SonarQube Cloud: each analysis's quality gate as it finishes, a project's issues, and its measures.

## Source

Written by hand from SonarSource's documentation, read on 2026-12-04: the Web API page
(<https://docs.sonarsource.com/sonarqube-server/2026.4/extension-guide/web-api.md>: bearer tokens, the measures
example), the webhooks pages (2026.4 for the payload, 10.4 for the `X-Sonar-Webhook-HMAC-SHA256` signature), and the
web services list SonarQube Cloud serves itself (<https://sonarcloud.io/api/webservices/list>: `api/issues/search`
and `api/measures/component`, their parameters and answers). Labels and descriptions are our own words.

## Signing in

**A user token** (a SonarQube credential): in SonarQube, **My Account → Security → Generate Tokens**, a token of type
*User*; the account needs Browse permission on the projects it reads. It is sent as `Authorization: Bearer ...`.

For a SonarQube Server of your own, give its address too (`https://sonar.example.com`); empty, SonarQube Cloud
(`sonarcloud.io`) is used.

## Actions

- **Find issues** (`search_issues`): a project's issues, every page up to 500 - only those one analysis found
  (`created_at`, the webhook's `analysedAt`), of a branch or a pull request, open or resolved.
- **Get a project's measures** (`get_measures`): measures by their metric keys (`coverage`, `bugs`, `code_smells`,
  `ncloc`, ...), of a branch or a pull request if given.

## Triggers

- **An analysis done** (`analysis_done`): each analysis SonarQube finishes, sent by a webhook - its project, branch
  (on editions with branches), revision, and quality gate with each condition (`metric`, `operator`, `value`,
  `errorThreshold`, `status`: `OK`, `ERROR` or `NO_VALUE`). The delivery is checked against its
  `X-Sonar-Webhook-HMAC-SHA256` signature (HMAC-SHA256 of the body, in hex). Make the webhook in SonarQube (Project
  Settings → Webhooks, or Administration → Configuration → Webhooks for every project) with this address and a
  secret, and put the same secret in the credential's webhook secret.

## Not done

- Registering the webhook from OpenDuct: SonarQube Cloud's `api/webhooks/create` needs an organization and SonarQube
  Server's needs administer rights; it is made in SonarQube's own pages instead.
- Changing issues (assigning, commenting, transitions), quality profiles, quality gates and projects' administration.
- The project is sent as `componentKeys`, the parameter SonarQube Cloud's list names. SonarQube Server 10.2 and later
  warn that it is deprecated (SonarSource's community forum says it is still taken); whether a Server
  still takes it is not confirmed here.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a list over two pages, a Server of
your own, the measures, a refusal, and the webhook signed and forged.

```sh
openduct app check apps/sonarqube --bar 80
openduct app test apps/sonarqube
```
