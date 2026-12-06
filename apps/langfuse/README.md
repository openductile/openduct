# Langfuse

AI observability in [Langfuse](https://langfuse.com): an AI step or agent run recorded as a trace with its model,
tokens, cost and time; observations found by name, user, session or time with their usage and cost; scores added;
prompts read; and a run for each change to a prompt's versions.

## Source

Written by hand from Langfuse's OpenAPI description, <https://cloud.langfuse.com/generated/api/openapi.yml> (version
4), its OpenTelemetry page, <https://langfuse.com/integrations/native/opentelemetry.md> (which attributes become a
trace's name, user, session and metadata, and an observation's type, model, input, output, usage and cost), and its
webhooks page, <https://langfuse.com/docs/prompt-management/features/webhooks-slack-integrations.md>, all read on
2026-12-04. Labels and descriptions are our own words.

## Signing in

**A project's API keys**: in Langfuse, the project's **Settings** → **API Keys** → **Create new API keys**: the public
key (`pk-lf-...`) and the secret key (`sk-lf-...`). **Data region**: `eu` (cloud.langfuse.com, the default), `us`,
`jp` or `hipaa`. **Webhook secret** (only for the trigger): shown when the webhook is made.

## Actions

- **Record an AI run as a trace** (`record_run`): a `generation` (one model call) or an `agent` run - its name,
  model, what it was asked and answered, input and output tokens, cost in US dollars, start and end, user, session
  and metadata - sent as OpenTelemetry (`/api/public/otel/v1/traces`, with `x-langfuse-ingestion-version: 4`, so it
  shows at once). The trace id is 32 hex characters, or any text (a run's id), made into one the same way each time,
  so steps of one run can be added to one trace.
- **Find observations** (`find_observations`): by name, user, session, trace, type or start time, with model, tokens,
  cost and time taken; up to 1,000.
- **Add a score** (`add_score`): a number, 1 or 0, or a category, on a trace or one of its observations.
- **Get a prompt** (`get_prompt`): the production version, or a label or version.

## Triggers

- **A prompt version added, relabelled or deleted** (`prompt_change`): set it up in Langfuse, **Prompts** →
  **Automations** → **Create Automation**: choose the actions, **Webhook**, this workflow's address; put the signing
  secret Langfuse shows in the credential. Each delivery is checked: `x-langfuse-signature` is `t=<time>,v1=<HMAC-SHA256
  of "<time>.<body>">`.

## Not done

- Self-hosted Langfuse (its own address), datasets, experiments, annotation queues, evaluators, models, comments,
  metrics, and deleting traces.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - an agent run recorded with its
tokens, cost and time, today's agent runs found in the US region, a score added, a prompt read, a refusal in Langfuse's
words, a signed prompt change, a forged one refused, and one not asked for.

```sh
openduct app check apps/langfuse --bar 80
openduct app test apps/langfuse
```
