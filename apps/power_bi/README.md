# Power BI

Datasets, reports and dashboards of [Power BI](https://powerbi.microsoft.com): listed and looked up, datasets
refreshed and queried with DAX, rows pushed to push datasets, reports copied and removed; and a workflow started when
a dataset's refresh ends or fails.

Written by hand from Microsoft's own description of the Power BI REST API,
<https://github.com/microsoft/PowerBI-CSharp/blob/feb3439a39a0/sdk/swaggers/swagger.json> (MIT licence; read
2026-11-28). The sign-in's addresses are those of Microsoft's own samples
(`github.com/microsoft/PowerBI-Developer-Samples` at `7d377d9e9b1f`, MIT). The API reference:
<https://learn.microsoft.com/rest/api/power-bi/>.

## Signing in

Both kinds need an app registered in the organisation's directory (Microsoft Entra admin center → **App
registrations → New registration**), with permissions of the **Power BI Service** API.

- **Sign in with Microsoft** (a person's work account): an app registered by whoever adds the credential, with the
  redirect address shown in the credential's form (`https://<your studio>/oauth/callback`) and these delegated
  permissions: `Dataset.ReadWrite.All`, `Report.ReadWrite.All`, `Dashboard.Read.All`, `Workspace.Read.All`. Its client
  id and secret are typed into the credential. The sign-in asks for what the app was given
  (`https://analysis.windows.net/powerbi/api/.default`) and for `offline_access`, so the token can be renewed.
- **An app of the organisation's own** (a service principal, no person signed in): the directory's tenant id, the
  app's client id and a client secret, traded for a token whenever one is needed. A Power BI admin must let service
  principals use the APIs, and the app must be added to each workspace it works in. It has no My workspace: every
  step names a workspace.

## Actions

Each takes the workspace's id (from **List workspaces**); left empty, it works in the signed-in person's My workspace.

- **Workspaces**: List workspaces (`list_groups`), List a workspace's people (`list_group_users`).
- **Datasets**: List (`list_datasets`), Look up (`get_dataset`), Refresh (`refresh_dataset`, the default), List a
  dataset's refreshes (`list_refreshes`), Query a dataset with DAX (`execute_query`: the rows of one table, at most
  100,000), Delete (`delete_dataset`).
- **Push datasets**: Add a push dataset (`create_dataset`), List its tables (`list_tables`), Add rows (`add_rows`),
  Empty a table (`delete_rows`).
- **Reports**: List (`list_reports`), Look up (`get_report`), List a report's pages (`list_report_pages`), Copy
  (`clone_report`), Delete (`delete_report`).
- **Dashboards**: List (`list_dashboards`), List a dashboard's tiles (`list_dashboard_tiles`).

A refresh is only started: Power BI answers that it took it, and **List a dataset's refreshes** or the triggers say
how it ended. On shared capacity a dataset may be refreshed eight times a day. Querying needs the tenant setting
**Dataset Execute Queries REST API** turned on.

## Triggers

- **A dataset's refresh ended** (`refresh_finished`), asked every 5 minutes: each refresh of a dataset that ended,
  with how (`Completed`, `Failed`, `Disabled`).
- **A dataset's refresh failed** (`refresh_failed`), asked every 5 minutes: only those that failed.

## Not done

- Enhanced refreshes (their options, details and cancelling), exporting a report to a file (it comes as a file after
  a wait), imports of files (multipart), embed tokens, gateways and data sources, dataflows, deployment pipelines,
  apps, scorecards and the admin calls: the description holds 287 calls, of which the 19 most used in workflows are
  here.
- Webhooks: the Power BI REST API has none.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Microsoft's description and its examples (`tests/`): what each request sends (with and
without a workspace, both sign-ins), answers of the described shapes, a refused query (the description names the status
400 and the words "DAX query failure"; where in the answer the words stand is taken to be `error.message`, as its error
record has it), and both polls.

```sh
openduct app check apps/power_bi --bar 80
openduct app test apps/power_bi
```
