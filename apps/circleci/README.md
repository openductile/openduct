# CircleCI

Pipelines on [CircleCI](https://circleci.com): started, followed, cancelled and run again, with their workflows, jobs, schedules, contexts and environment variables.

Made with `openduct app from-openapi` from CircleCI's own API description, <https://circleci.com/api/v2/openapi.json> (API v2, OpenAPI 3.0, fetched 2026-11-28; the description's licence is MIT), then finished by hand. The webhook triggers are written from <https://circleci.com/docs/guides/integration/outbound-webhooks/> and <https://circleci.com/docs/reference/outbound-webhooks-reference/> (read 2026-11-28). The vendor's API reference: <https://circleci.com/docs/api/v2/>.

## Signing in

- **A personal API token** (`circleci`): made under **User Settings > Personal API Tokens** at app.circleci.com; sent in the header `Circle-Token`. Project tokens do not work with API v2.

A project is named by its slug, `vcs/organization/project` - `gh/acme/storefront`, or `circleci/<organization id>/<project id>` for GitLab and GitHub App projects.

## Actions

- **List contexts** (`list_contexts`): List all contexts for an owner.
- **List an organization's pipelines** (`list_pipelines`): Returns all pipelines for the most recently built projects (max 250) you follow in an organization.
- **List a project's flaky tests** (`list_flaky_tests`): Get a list of flaky tests for a given project.
- **List a project's environment variables** (`list_env_vars`): A project's environment variables; each value is masked but for its last four characters.
- **List a project's pipelines** (`list_project_pipelines`): Returns all pipelines for this project.
- **List my pipelines in a project** (`list_my_pipelines`): Returns a sequence of all pipelines for this project triggered by the user.
- **List a project's schedules** (`list_schedules`): The schedules that start a project's pipelines (not on CircleCI Server).
- **List a pipeline's workflows** (`list_pipeline_workflows`): Returns a paginated list of workflows by pipeline ID.
- **List a workflow's jobs** (`list_workflow_jobs`): Returns a sequence of jobs for a workflow.
- **Get a project** (`get_project`): Retrieves a project by project slug.
- **Add an environment variable** (`create_env_var`): Creates a new environment variable.
- **Start a pipeline** (`trigger_pipeline`): Starts a new pipeline on a project, on a branch or a tag, with pipeline parameters if given. CircleCI now recommends Start a pipeline from a pipeline definition.
- **Create a schedule** (`create_schedule`): Makes a schedule that starts a project's pipeline at the times its timetable says (not on CircleCI Server).
- **Get a pipeline** (`get_pipeline`): Returns a pipeline by the pipeline ID.
- **Get a workflow's recent runs** (`get_workflow_runs`): The recent runs of one workflow of a project, of a branch or all, with each run's status, duration and credits.
- **Get a pipeline by its number** (`get_pipeline_by_number`): Returns a pipeline by the pipeline number.
- **Get a workflow** (`get_workflow`): Returns summary fields of a workflow by ID.
- **Get a job** (`get_job`): One job by its id, with its status and when it started and stopped (not on CircleCI Server).
- **Approve a waiting job** (`approve_job`): Approves a pending approval job in a workflow.
- **Get the signed-in user** (`get_current_user`): The account the token belongs to.
- **Cancel a job** (`cancel_job`): Stops a job of a project, by its job number.
- **Cancel a workflow** (`cancel_workflow`): Cancels a running workflow.
- **Run a workflow again** (`rerun_workflow`): Reruns a workflow.
- **Start a pipeline from a pipeline definition** (`run_pipeline`): Starts a new pipeline of one pipeline definition of a project - CircleCI's recommended way, for every kind of project but GitLab (not on CircleCI Server).
- **Remove an environment variable** (`delete_env_var`): Removes one environment variable from a project, by its name.

## Triggers

- **A workflow ended** (`workflow_completed`): Each workflow of a project that ends - passed, failed, cancelled - as CircleCI sends it, signed. Turning the workflow on asks CircleCI to send them, and turning it off stops it.
- **A job ended** (`job_completed`): Each job of a project that ends - passed, failed, cancelled - as CircleCI sends it, signed. Turning the workflow on asks CircleCI to send them, and turning it off stops it.

CircleCI signs each delivery with HMAC-SHA256 of the body under the webhook's signing secret, in the header `circleci-signature` (`v1=...`). Turning a workflow on makes the webhook on the project (`POST /webhook`) with a secret made for it; turning it off removes it.

## Not done

- The other 87 operations of the description: insights summaries, checkout keys, context variables and restrictions, pipeline definitions and their triggers, groups, usage exports, policies, OIDC claims, deploys, OpenTelemetry exporters, organization and project creation and removal.
- Job artifacts and test results (API v2 paths the description does not hold).
- CircleCI Server (another address).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges made from the API description's schemas (`tests/`), with made-up values: what each request must send, and an answer that fits; the triggers' registration, signed deliveries (signatures computed as CircleCI documents) and a forged one.

```sh
openduct app check apps/circleci --bar 80
openduct app test apps/circleci
```
