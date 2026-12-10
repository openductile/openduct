# Azure DevOps

Work items in [Azure Boards](https://azure.microsoft.com/products/devops/boards) (Azure DevOps Services): found with
a WIQL query, read, created, changed and commented on, and a run for each work item created, changed or commented on.

## Source

Written by hand from the Azure DevOps Services REST API 7.1 reference
(<https://learn.microsoft.com/en-us/rest/api/azure/devops/wit/>), read on 2026-12-04: Work Items - Get, Create,
Update (JSON Patch, `application/json-patch+json`), Get Work Items Batch (at most 200), Wiql - Query By Wiql, Comments
- Add Comment (`7.1-preview.4`), Updates - Get (the shape of a change), and the scopes `vso.work` and
`vso.work_write`. Signing in is from "Use personal access tokens" and "OAuth 2.0 authentication" /
"Microsoft Entra OAuth apps"; the trigger from "Service hooks events" and "Webhooks with Azure DevOps". Labels and
descriptions are our own words.

## Signing in

- **A personal access token**: in Azure DevOps, **User settings** → **Personal access tokens** → **New Token**, scope
  **Work Items: Read & write**. Give the organization's name too, as in `dev.azure.com/<organization>`. It is sent
  as HTTP basic with an empty user name, as Azure DevOps asks.
- **Sign in with Microsoft (Entra ID)**: whoever adds the credential registers an app in Microsoft Entra ID (App
  registrations → New registration, the callback address shown in the credential's form as a Web redirect URI), adds
  the delegated permission **Azure DevOps → vso.work_write**, and types its client id and secret into the credential.
  Azure DevOps' own OAuth takes no new apps since April 2025. With this sign-in each step names the `organization`. It
  works for work and school accounts in the tenant the organization is connected to (not personal Microsoft accounts).
- **Webhook token** (only for the trigger, on the token credential): any long random text of your choice; it goes
  after the service hook's address as `?token=...`.

## Actions

- **Find work items** (`find_work_items`): the ids a WIQL query finds, up to 200.
- **Get work items** (`get_work_items`): up to 200 by id, with all their fields or only those named.
- **Get a work item** (`get_work_item`): its fields (`System.Title`, `System.State`, `System.AssignedTo`, ...) and
  its web address (`_links.html.href`).
- **Create a work item** (`create_work_item`): a Bug, Task, User Story, Issue or other type, with title, description,
  assignee, area, iteration, tags and any other field by its reference name.
- **Change a work item** (`update_work_item`): its state and the same fields, with a note in its history.
- **Comment on a work item** (`add_comment`).

## Triggers

- **A work item created, changed or commented on** (`work_item_event`): by default `workitem.updated`. Set it up in
  Azure DevOps: **Project settings** → **Service hooks** → **Create subscription** → **Web Hooks**, the event (for
  state changes: *Work item updated* with the **Field** filter set to *State*), then the workflow's address followed
  by `?token=` and the credential's webhook token as the URL, and *Resource details to send: All*. A service hook
  signs nothing: the token in the address must match, or the delivery is refused. For a change, `resource` is the
  update: `workItemId`, the changed `fields` each with `oldValue` and `newValue`, and `revision` with every field.

## Not done

- Pipelines, repositories, pull requests, test plans, attachments, links between work items, and registering service
  hooks from here.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a WIQL query, two work items read
in one batch, one read, one created through the Microsoft sign-in, one moved to Resolved, a comment, a refusal in Azure
DevOps' words, a state change delivered with its token, one with another token refused, and one of an event not asked
for.

```sh
openduct app check apps/azure_devops --bar 80
openduct app test apps/azure_devops
```
