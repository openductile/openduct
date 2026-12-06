# Rundeck

Jobs on a [Rundeck](https://www.rundeck.com) (Runbook Automation) server: run, followed, stopped, switched on and off, with their executions, output, nodes and one-off commands.

Made with `openduct app from-openapi` from Rundeck's own API description, <https://github.com/rundeck/docs/blob/19df73376e25cc32558ea210b6c080ec0126e8e4/docs/.vuepress/public/files/rundeck-api.yml> (OpenAPI 3.0, API version 60; the description's licence is Apache-2.0), then finished by hand from the API reference, <https://docs.rundeck.com/docs/api/> (read 2026-11-28), which says what each request answers - the description holds few answers. Labels and descriptions are our own words.

## Signing in

- **An API token** (`rundeck`): made under your profile's **User API Tokens**; sent in the header `X-Rundeck-Auth-Token`. The credential also holds the server's API address with the API version your Rundeck has, such as `https://rundeck.example.com/api/56` (the reference lists which version came with which release; the description here is of version 60).

## Actions

- **Run a job** (`run_job`): Starts a job now, or at a time given, with its options.
- **List a project's jobs** (`list_jobs`): The jobs of a project - by name, group or tags if given.
- **Get a job** (`get_job`): One job - its name, group, description, schedule and options.
- **List a job's executions** (`list_job_executions`): The executions of one job, in one state if given.
- **Get an execution** (`get_execution`): One execution - its state, who started it, when it started and ended, its job and the nodes it ran on.
- **Get an execution's output** (`get_execution_output`): What an execution printed, line by line, and whether it is complete.
- **Stop an execution** (`abort_execution`): Stops an execution that is running.
- **List a project's executions** (`list_executions`): The executions of a project - in one state, of one job or user, or within a time if given.
- **List running executions** (`list_running_executions`): The executions now running in a project (* for every project).
- **Get a project** (`get_project`): One project - its name, description and settings.
- **List projects** (`list_projects`): The projects the token may see.
- **Get a node** (`get_node`): One node of a project, with its attributes.
- **List a project's history** (`list_history`): What ran in a project - jobs and one-off commands - with how each ended.
- **List a project's nodes** (`list_nodes`): The nodes of a project, by name, each with its attributes - all, or those a node filter matches.
- **Run a command on nodes** (`run_command`): Runs one shell command on the nodes a filter matches, as a one-off execution.
- **Run a script on nodes** (`run_script`): Runs a script on the nodes a filter matches, as a one-off execution.
- **Let a job run again** (`enable_job`): Lets a job be run again after it was stopped from running.
- **Stop a job from running** (`disable_job`): Stops a job from being run, by anyone or by its schedule, until it is let again.
- **Turn a job's schedule on** (`enable_schedule`): Turns a job's schedule on again.
- **Turn a job's schedule off** (`disable_schedule`): Turns a job's schedule off; the job can still be run by hand.
- **Get the server's information** (`get_system_info`): The server's version, its API version and how it is doing.
- **Remove an execution** (`delete_execution`): Removes one execution and its log.

## Triggers

- **An execution ended** (`execution_finished`): Each execution in a project that ends in the state chosen - failed by default - asked for every few minutes.

The poll asks for the project's executions that ended within the last day in the state chosen, and starts a run for each not seen before; the first poll starts from now.

## Not done

- The other 230 operations of the description: jobs imported, exported and removed, projects made and configured, key storage, ACLs, SCM, webhooks, tokens, users, runners and the Enterprise ones.
- Scripts sent as files, and commands run from an address.
- Rundeck's own webhooks and job notifications as triggers (set in each job; they are not signed).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API reference's answers and the description's requests (`tests/`), with made-up values: a job run with options, executions over two pages, a command run, the trigger's poll, a refusal.

```sh
openduct app check apps/rundeck --bar 80
openduct app test apps/rundeck
```
