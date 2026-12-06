# Microsoft Clarity

A [Microsoft Clarity](https://clarity.microsoft.com) project's dashboard numbers for the last one to three days -
traffic, scroll depth, engagement time, dead and rage clicks, errors - broken down by page, device, country or source.

## Source

Written by hand from Microsoft's
[Clarity Data Export API](https://learn.microsoft.com/en-us/clarity/setup-and-installation/clarity-data-export-api)
page (updated 2025-12-05), read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

**A project's API token** (`microsoft_clarity`): a project admin opens the Clarity project, **Settings → Data Export →
Generate new API token**, names it, and copies it. Replace the token when someone with access leaves the project.

## Actions

- **Get the dashboard's numbers** (`get_insights`): over the last 1, 2 or 3 days (24, 48 or 72 hours, in UTC), broken
  down by up to three of `Browser`, `Device`, `Country/Region`, `OS`, `Source`, `Medium`, `Campaign`, `Channel` or
  `URL`. The answer is a list of metrics, each `{ metricName, information }`, `information` being its rows with the
  dimensions asked for. Microsoft's page names the metrics (Traffic, Scroll Depth, Engagement Time, Dead Click Count,
  Rage Click Count, Excessive Scroll, Quickback Click, Script Error Count, Error Click Count ...) and shows Traffic's
  row fields (`totalSessionCount`, `totalBotSessionCount`, `distantUserCount`, `PagesPerSessionPercentage`); the other
  metrics' row fields are not documented, so they are passed on as Clarity sends them.

Clarity allows **10 requests a project a day**, at most 1,000 rows each, with no further pages; a request over the
day's limit is refused (429). A workflow should ask once or twice a day.

## Triggers

None: a workflow on a schedule reads what it needs (see the actions above).

## Not done

- Anything older than three days (Clarity's API gives no more), recordings, heatmaps and the AI features.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - traffic by OS as Microsoft's
sample answers, a range over three days asked as three, and a refused token.

```sh
openduct app check apps/microsoft_clarity --bar 80
openduct app test apps/microsoft_clarity
```
