# Mubert

Royalty-free music from [Mubert](https://mubert.com): a track, jingle, loop or mix made from a prompt or a channel, ready-made tracks found in its library, and music streamed without end.

## Signing in

Mubert's API has two kinds of credential, and each action says which it takes:

- **A customer's id and access token** (`mubert`): for making and finding music. Sent as the `customer-id` and
  `access-token` headers. A company makes its customers with **Create a customer**, whose answer holds both.
- **A company's id and license token** (`mubert_company`): for managing customers and licenses. Sent as the
  `company-id` and `license-token` headers. Mubert gives them with an API plan (<https://mubert.com/api/plans>).

## How a track is made

**Make a track** (`create_track`) answers at once with the track; its music is made in the background. A workflow
waits (a `wait` step), then **Get a track** (`get_track`) until a generation's `status` is `done`: its `url` is the
address to download the file from, until `expired_at`.

## Actions

- As a customer - tracks: `create_track`, `record_track`, `get_stored_track`, `get_track`, `get_track_by_session`,
  `list_tracks`, **Change a track** (`edit_track`), **Make a track like another** (`create_similar_track`).
- As a customer - library and channels: `list_channels`, **Find tracks in the music library** (`search_library`),
  `get_library_filters`.
- As a customer - streaming: `get_stream_link`, `restart_stream`, `set_stream_intensity`, `set_stream_loop`.
- As a company: `list_customers`, `create_customer`, `get_customer`, `get_customer_by_custom_id`,
  `delete_customer`, `list_licenses`, `get_license`.

## Triggers

None. A license can name an address Mubert calls when a track is made (`webhook_url`), but the description names no
signature on the call, so a workflow asks with **Get a track**.

## Source

Facts (host, paths, fields, sign-ins, refusals) from Mubert's own API description,
<https://music-api.mubert.com/swagger-doc/openapi-prod.json> ("Mubert AI Music API v3" 3.0, OpenAPI 3.0, fetched
2026-11-28, as <https://mubert.com/llms.txt> names it; the description states no licence of its own, so the labels
and descriptions here are our own words). Written by hand after `openduct app from-openapi` showed the operations.

## Not done

- Buying and cancelling subscriptions, prices, the billing portal.
- Changing a customer or a license (its webhook).
- Music for a picture (`image` of Make a track): Mubert takes the picture as a file sent with the request (an
  upload), not by its address.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`) made from the API description, with made-up values; the two refusals are the description's
own examples.

```sh
openduct app check apps/mubert --bar 80
openduct app test apps/mubert
```
