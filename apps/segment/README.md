# Segment

Events sent to [Segment](https://segment.com) - what people did, who they are, the company they belong to - and a
workspace's sources.

Written by hand from Segment's own reference pages, read 2026-11-28; the words here are our own:

- the HTTP Tracking API, <https://www.twilio.com/docs/segment/connections/sources/catalog/libraries/server/http-api>
  (authentication, regional addresses, Identify, Track, Page, Screen, Group, Alias, Batch, limits, errors);
- the Public API, <https://docs.segmentapis.com> (Getting Started, Pagination, Sources).

Neither page names a licence; no text of theirs is reused.

## Signing in

- **A source's write key** (`segment`): under **Connections > Sources > the source > Settings > API Keys**. Sent as
  HTTP basic, the write key as the user name with no password, as Segment documents. For the seven calls that send
  events. A workspace in the EU gives the other address, `https://events.eu1.segmentapis.com/v1`.
- **A Public API token** (`segment_public_api`): made by a workspace owner under **Settings > Workspace settings >
  Access Management > Tokens**; sent as `Authorization: Bearer`. For the actions on sources. A workspace in the EU
  gives the other address, `https://eu1.api.segmentapis.com`.

Each action says which sign-in it needs: an event sent with a Public API token, or a source read with a write key,
is refused by Segment.

## Actions

With the write key:

- **Record what someone did** (`track`, the default): an event with its properties, for a user id or an anonymous id.
- **Say who someone is** (`identify`): a person's traits kept with their id.
- **Put someone in a company or account** (`group`).
- **Record a page view** (`page`) and **Record a screen view** (`screen`).
- **Join two ids of one person** (`alias`).
- **Send several calls at once** (`batch`): up to 500 KB a request, each call under 32 KB.

With a Public API token:

- **List sources** (`list_sources`), **Get a source** (`get_source`), **Create a source** (`create_source`),
  **Change a source** (`update_source`), **Remove a source** (`delete_source`).
- **List a source's destinations** (`list_source_destinations`) and **List a source's warehouses**
  (`list_source_warehouses`).

## Not done

- The rest of the Public API: destinations, warehouses, tracking plans, functions, users and groups, labels,
  transformations, audit trail, deletion and suppression requests.
- Signing in to the Tracking API with OAuth (Segment's third way; the write key ways are offered).
- Triggers: Segment sends events on through its own destinations (a webhook destination set up in Segment's pages),
  not through this API.
- What Segment answers an accepted event with is not in its reference (it says only: 200); the recordings answer
  with an empty record, and the event actions name no output.
- The Public API's reference does not say how a last page is told; the lists stop when the answer names no next
  cursor, as its pagination example suggests.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference pages (`tests/`), with made-up values: each event call, an EU address for
both sign-ins, sources over two pages, a refusal.

```sh
openduct app check apps/segment --bar 80
openduct app test apps/segment
```
