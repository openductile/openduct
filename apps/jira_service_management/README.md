# Jira Service Management

Service requests in [Jira Service Management](https://www.atlassian.com/software/jira/service-management): a
request raised, for a customer if you like, requests listed and looked up, a comment added, and the service desks
and their queues listed.

## Source

Written by hand from Atlassian's Jira Service Management Cloud REST API, read on 2026-12-19: the introduction at
<https://developer.atlassian.com/cloud/jira/service-desk/rest/intro/>, Basic auth for REST APIs at
<https://developer.atlassian.com/cloud/jira/service-desk/basic-auth-for-rest-apis/>, and the API's description at
<https://developer.atlassian.com/cloud/jira/service-desk/swagger.v3.json>. Labels and descriptions are our own
words.

## Signing in

- **Site name**: `acme` for `acme.atlassian.net`.
- **Email address** of the Atlassian account, and an **API token** made at id.atlassian.com under Security, API
  tokens. They are sent as HTTP basic authentication. What the account may see and do is what the requests give.

## Actions

Lists follow Atlassian's pages (`start`, 50 at a time) until `isLastPage`.

- **List service desks** (`list_service_desks`). What Check asks.
- **List a service desk's queues** (`list_queues`): with each queue's count of requests; the account must be an
  agent of the desk.
- **Raise a service request** (`create_request`): `service_desk_id`, `request_type_id` and `summary` are required
  here; a request type may require more fields, which this action does not send.
- **List service requests** (`list_requests`): `request_status` is `OPEN_REQUESTS`, `CLOSED_REQUESTS` or
  `ALL_REQUESTS`. The default action.
- **Look up a service request** (`get_request`).
- **Add a comment to a request** (`add_comment`): public unless `public` is false.

## Limits

- A request type's own fields and forms, attachments, approvals, transitions, SLAs, customers, organizations and
  the knowledge base are not done.
- Signing in through an Atlassian OAuth 2.0 app is not done: this is an account's API token.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (requests over two pages) and a refusal (404, in the description's
error shape), with made-up data shaped as the description's examples.

```sh
openduct app check apps/jira_service_management --bar 80
openduct app test apps/jira_service_management
```
