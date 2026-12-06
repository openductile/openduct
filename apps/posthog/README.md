# PostHog

Product analytics on [PostHog](https://posthog.com): events captured, people, feature flags, insights, dashboards, cohorts, annotations and queries.

Made with `openduct app from-openapi` from PostHog's own API description, <https://us.posthog.com/api/schema/> (OpenAPI 3.1, fetched 2026-11-28; it names no licence of its own - it is generated from PostHog's source, <https://github.com/PostHog/posthog>, MIT outside `ee/`), then finished by hand: 21 of its operations, with labels and descriptions in our own words. Capturing events is written from <https://posthog.com/docs/api/capture> (read 2026-11-28). The vendor's API reference: <https://posthog.com/docs/api>.

## Signing in

- **A personal API key** (`posthog`): made under **Settings > Personal API keys**, with the scopes for what the workflow does (such as `feature_flag:write`, `person:read`, `query:read`); sent as `Authorization: Bearer`. The credential also holds the project's id, which every request names. For everything but capturing.
- **A project token** (`posthog_project`): the project's public token (**Settings > Project**), sent in the body. For **Capture an event** and **Capture several events** only, which go to PostHog's capture address (`us.i.posthog.com`).

Both take another address: `https://eu.posthog.com` (and `https://eu.i.posthog.com` for capturing) for EU Cloud, or your own PostHog's.

## Actions

- **Capture an event** (`capture_event`): Sends one event of a person (their distinct id) to the project, with properties if given. Sign in with the project token.
- **Capture several events** (`capture_batch`): Sends a list of events to the project in one request. Sign in with the project token.
- **Run a query** (`run_query`): Runs a query over the project's data - HogQL (SQL) or any other PostHog query - and gives its results.
- **List people** (`list_persons`): The people of the project - by email, distinct id or a search if given.
- **List feature flags** (`list_feature_flags`): The project's feature flags - only those on, of one kind or matching a search if given.
- **List annotations** (`list_annotations`): The notes marked on the project's charts.
- **List events** (`list_events`): The project's events, the newest first - of one name, person or distinct id if given. PostHog recommends Run a query for anything but small exports.
- **List experiments** (`list_experiments`): The project's experiments.
- **List surveys** (`list_surveys`): The project's surveys.
- **List insights** (`list_insights`): The project's insights - saved ones, of one kind or matching a search if given.
- **List cohorts** (`list_cohorts`): The project's cohorts of people.
- **List dashboards** (`list_dashboards`): The project's dashboards.
- **List actions** (`list_actions`): The project's actions: named sets of events.
- **List session recordings** (`list_session_recordings`): The project's session recordings, the newest first.
- **Create a feature flag** (`create_feature_flag`): Makes a feature flag with a key, and the release conditions if given.
- **Add an annotation** (`create_annotation`): Marks a time on the project's charts with a note - a release, a campaign.
- **Get a person** (`get_person`): One person - their properties and distinct ids.
- **Get a feature flag** (`get_feature_flag`): One feature flag - its key, whether it is on, and who gets it.
- **Get an insight** (`get_insight`): One insight, with its query and last results.
- **Get a cohort** (`get_cohort`): One cohort - its name, its conditions and how many people are in it.
- **Get a dashboard** (`get_dashboard`): One dashboard, with its tiles.
- **Change a feature flag** (`update_feature_flag`): Changes a feature flag - turns it on or off, renames it, or changes who gets it.
- **Remove a feature flag** (`delete_feature_flag`): Removes a feature flag (PostHog marks it deleted; it keeps no hard delete).

## Not done

- The other operations of the description (about 2,800): experiments, surveys, actions and cohorts made or changed, session recording details, batch exports, data warehouse, error tracking, organizations and members.
- Evaluating feature flags for a person (`/flags`), and aliases.
- What PostHog answers a captured event with is not in its reference; the recordings answer with an empty record.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges made from the API description's schemas (`tests/`), with made-up values: what each request must send, and an answer that fits; events captured with the project token.

```sh
openduct app check apps/posthog --bar 80
openduct app test apps/posthog
```
