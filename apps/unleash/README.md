# Unleash

Feature flags on an [Unleash](https://www.getunleash.io) server through its Admin API: listed, searched, created, switched on and off by environment, archived, with their strategies, tags and events.

Made with `openduct app from-openapi` from the OpenAPI description Unleash serves from its own hosted demo, <https://app.unleash-hosted.com/demo/docs/openapi.json> (OpenAPI 3.0, Unleash 8.3.1, fetched 2026-11-28) - every Unleash serves its own at `/docs/openapi.json`. Unleash's licence is AGPL-3.0 (<https://github.com/Unleash/unleash>), so no text of the description is kept: the labels and descriptions are our own words. The vendor's API overview: <https://docs.getunleash.io/api-overview>.

## Signing in

- **An API token** (`unleash`): a personal access token (your profile, **Personal API tokens**) or an admin API token; sent as the `Authorization` header, as it is. The credential also holds your Unleash's address - a hosted one such as `https://app.unleash-hosted.com/acme`, or your own server's.

## Actions

- **List a project's feature flags** (`list_features`): The feature flags of one project, each with whether it is on in each environment.
- **Search feature flags** (`search_features`): Feature flags across projects - by text, project, state, type or tag - the first 50 a page.
- **Get a feature flag** (`get_feature`): One feature flag - its type, description, and its state and strategies in each environment.
- **Create a feature flag** (`create_feature`): Makes a new feature flag in a project; it starts switched off everywhere.
- **Change a feature flag** (`update_feature`): Changes a flag's description or type, or marks it stale.
- **Turn a flag on** (`turn_on`): Switches a flag on in one environment.
- **Turn a flag off** (`turn_off`): Switches a flag off in one environment.
- **Archive a feature flag** (`archive_feature`): Archives a flag: it is off everywhere and out of the lists, and can be brought back.
- **Bring an archived flag back** (`revive_feature`): Brings an archived flag back into its project.
- **Get a flag in an environment** (`get_feature_environment`): One flag in one environment - whether it is on, and its strategies there.
- **List a flag's strategies** (`list_feature_strategies`): The activation strategies of a flag in one environment.
- **Add a strategy to a flag** (`add_strategy`): Adds an activation strategy to a flag in one environment - a gradual rollout to a share of users, for instance.
- **List a flag's tags** (`list_feature_tags`): The tags on one flag.
- **Tag a flag** (`add_tag`): Puts a tag on a flag.
- **Take a tag off a flag** (`remove_tag`): Takes one tag off a flag.
- **List a flag's events** (`list_feature_events`): What was done to one flag, the newest first.
- **List events** (`list_events`): What was last done on the server - flags made, switched, changed - in one project if given.
- **List projects** (`list_projects`): The server's projects, each with how many flags and members it has.
- **List environments** (`list_environments`): The server's environments, such as development and production.
- **List strategy types** (`list_strategies`): The kinds of activation strategy the server knows.
- **List segments** (`list_segments`): The segments: named sets of constraints that strategies share.
- **List tags** (`list_tags`): Every tag in use.
- **List flag types** (`list_feature_types`): The types a flag may have, each with how long it is expected to live.

## Triggers

- **Something changed on the server** (`new_event`): Each new event - a flag made, switched on or off, changed, archived - in one project if given, asked for every few minutes among the latest.

The poll asks for the server's latest events and starts a run for each not seen before; the first poll starts from now. A run's value is the event: its `type`, `featureName`, `project`, `environment`, who did it (`createdBy`) and what changed (`data`, `preData`).

## Not done

- The other 226 operations of the description: strategies changed or removed, variants, dependencies, segments and context fields made, projects made, change requests, users, groups and roles, API tokens, addons, exports and imports, metrics, and the Enterprise ones.
- The Client and Frontend APIs that SDKs use to evaluate flags (other tokens).
- Unleash's own integrations (set up on the server) as a trigger.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges made from the API description's schemas (`tests/`), with made-up values: what each request must send, and an answer that fits; a search over two pages, the trigger's poll.

```sh
openduct app check apps/unleash --bar 80
openduct app test apps/unleash
```
