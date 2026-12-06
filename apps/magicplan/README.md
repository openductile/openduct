# magicplan

Floor plans measured with [magicplan](https://www.magicplan.app): the workspace's projects, each plan's
measurements floor by floor and room by room, the files exported, and a run each time a user sends a plan with the
workspace's custom export button.

## Source

Written by hand from magicplan's REST API v2 reference and OpenAPI description
(<https://apidocs.magicplan.app/reference>, read 2026-12-04), and its guides "Authentication and Headers" and
"Webhook Documentation: Project Updated" (the custom export button's POST and the `<MagicPlanService>` answer it
expects). Labels and descriptions are our own words.

## Signing in

**An API key and customer id**: a workspace admin opens magicplan Cloud → **API & Integrations** and generates
them. They are sent as the `customer` and `key` headers. The API is for workspaces magicplan has given API access.

## Actions

- **List projects** (`list_projects`): by name or assigned user, newest change first unless said, every page (up to
  500).
- **Get a project** (`get_project`): name, description, address, the plan's id (`plan_id`), team, user, a link to it
  in magicplan Cloud and an id from your own system (`external_reference_id`).
- **Get a plan's measurements** (`get_plan_statistics`): areas (with and without walls), perimeters, wall surfaces,
  heights, volumes, doors, windows and furniture for the plan, each floor and each room, in the plan's `units`
  (`metric` or `imperial`).
- **List a project's files** (`list_project_files`): the PDF, images, DXF, XML and reports, each with its address.
- **Point the export button at an address** (`set_export_address`): the workspace's `webhook_url` (and the button's
  name, description, logo and the files made), with magicplan's Workspace API.

## Triggers

- **A plan exported** (`plan_exported`): each time a user presses the custom export button in the magicplan app. The
  run gets `title`, `plan_id`, `project_id`, `email` (who sent it), `listing` (your own project id, when linked) and
  the addresses of the PDF, XML and first floor's JPG (valid for an hour). magicplan puts the workspace's API key in
  each delivery: one whose key is not the credential's is refused. The key is not passed on to the run. The
  workflow answers `<MagicPlanService><status>0</status></MagicPlanService>`, so the user sees the export succeed.
  To set it up, run **Point the export button at an address** once with the workflow's address.

## Not done

- Creating, archiving and deleting projects, uploading files, teams, members, forms and estimates.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - projects over two pages, a
project, a plan's measurements, its files, the export address set, a plan not found, and an export delivered with the
right key and with a wrong one.

```sh
openduct app check apps/magicplan --bar 80
openduct app test apps/magicplan
```
