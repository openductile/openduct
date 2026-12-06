# CrewAI

Crews deployed on [CrewAI](https://www.crewai.com) AMP, started with their inputs, and their results read when they
finish.

## Source

Written by hand from the CrewAI AMP API reference, <https://docs.crewai.com/en/api-reference/introduction> (read
2026-12-04): each deployed crew's own address, `GET /inputs`, `POST /kickoff` and `GET /status/{kickoff_id}`. The
labels and descriptions are our own words.

## Signing in

**A deployed crew's token** (`crewai`): one credential per crew. On the crew's page in CrewAI, its address
(`https://<crew>.crewai.com`) and, in the **Status** tab, its **Bearer Token**. It is sent as
`Authorization: Bearer <token>`.

## Actions

- **The crew's inputs** (`get_inputs`): the names of the inputs it takes (`inputs`) and of those it cannot start
  without (`required_inputs`).
- **Start the crew** (`kickoff`, the default): with its `inputs` by name (texts), and `meta` if wanted; gives the run's
  `kickoff_id`. A crew runs for minutes or longer: `crew_webhook_url` is called when it has finished (a workflow's
  **Wait** for a call takes it), `task_webhook_url` as each task finishes and `step_webhook_url` at each step.
- **A run's status and result** (`get_status`): `running` (with `current_task` and `progress`), `completed` (with
  `result.output`, each task's output, and `execution_time` in seconds), or `state` `FAILED`, with the reason in
  `status`.

## Triggers

None.

## Not done

- Crews run in your own code (the open-source framework) rather than deployed on CrewAI, and the user-scoped token.
- Checking the signature of CrewAI's calls to the webhook addresses.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): requests and answers written from the reference above, with
made-up data.

```sh
openduct app check apps/crewai --bar 80
openduct app test apps/crewai
```
