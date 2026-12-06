# Kit

Subscribers, tags, forms, sequences and broadcasts in [Kit](https://kit.com), the email service for creators formerly
named ConvertKit.

Hosts, paths and fields come from Kit's own API description, <https://developers.kit.com/api-reference/v4.json>
(Kit API 4.0, OpenAPI 3.0; fetched 2026-11-28), and, for the trigger, from its pages on webhooks
(<https://developers.kit.com/webhooks/verifying-signatures>, `/webhooks/delivery-format`, `/webhooks/event-types`;
read 2026-11-28). They state no licence, so their wording is not reused: the labels and descriptions here are our own.
Written by hand after `openduct app from-openapi` showed the operations. The vendor's API reference:
<https://developers.kit.com/api-reference/overview>.

## Signing in

- **An API key** (`kit`): make a V4 API key in the developer settings of your Kit account. It goes in the header `X-Kit-Api-Key`.
  Kit does not let a key read or record purchases; those need the sign-in below.
- **Sign in with Kit** (`kit_oauth`): a sign-in at Kit (OAuth 2.0, scope `public`). Once for the installation, its
  admin creates an app in Kit's developer settings, turns on API access for it, gives it the callback
  address shown under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`) as a redirect URI, and
  enters its client ID and secret there. Then each workspace **Connects** its account under Credentials.

## Actions

- **Look up the account** (`get_account`).
- Subscribers: **List subscribers** (`list_subscribers`: by status, exact email, or dates), **Look up a subscriber**
  (`get_subscriber`), **Add or change a subscriber** (`save_subscriber`: by email address), **Change a subscriber**
  (`update_subscriber`), **Unsubscribe a subscriber** (`unsubscribe_subscriber`), **List a subscriber's tags**
  (`list_subscriber_tags`).
- Tags: **List tags** (`list_tags`), **Add a tag** (`create_tag`), **Tag a subscriber** (`tag_subscriber`), **Take a
  tag off a subscriber** (`untag_subscriber`), **List a tag's subscribers** (`list_tag_subscribers`).
- Forms: **List forms and landing pages** (`list_forms`), **Add a subscriber to a form** (`add_to_form`).
- Sequences: **List sequences** (`list_sequences`), **Add a subscriber to a sequence** (`add_to_sequence`).
- Broadcasts: **List broadcasts** (`list_broadcasts`), **Look up a broadcast** (`get_broadcast`), **Write a
  broadcast** (`create_broadcast`: a draft, or scheduled), **Look up a broadcast's figures** (`get_broadcast_stats`).
- **List custom fields** (`list_custom_fields`), **Add a custom field** (`create_custom_field`), **List segments**
  (`list_segments`).
- Purchases (a sign-in with Kit only): **List purchases** (`list_purchases`), **Record a purchase**
  (`create_purchase`).

Lists read 500 a page, following Kit's cursor.

## Triggers

- **Something happens to a subscriber** (`subscriber_event`): Kit's webhook deliveries - a new subscriber unless other
  events are named (`subscriber.unsubscribed`, `subscriber.subscribed_to_form`, `subscriber.tag_added`,
  `broadcast.sent`...). Turning the workflow on adds a webhook endpoint to the account (`POST /v4/webhook_endpoints`)
  and keeps the signing secret Kit answers with; turning it off removes it. Each delivery is checked against its
  `X-Kit-Signature` header (`t=...,v1=...`: HMAC-SHA256 of `{t}.{body}`, hex), and one signed more than five minutes
  ago is refused. A delivery holds 1 to 100 events of one kind; each is a run, with `id`, `type`, `created` and `data`.

## Not done

- Bulk operations (`/v4/bulk/*`, a sign-in with Kit only, answered later through a callback), sequence emails,
  snippets, posts, email templates, Kit Fields, pinned locations, the account's colours and figures, and the webhook
  endpoints as actions (the trigger makes and removes its own).
- While Kit rotates an endpoint's secret its header carries two `v1` signatures; the trigger checks one, and the
  workflow's own endpoint is never rotated by OpenDuct.
- The previous generation of Kit's webhooks (`/v4/webhooks`), which are not signed.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API description's requests and answers (`tests/`), with made-up people on reserved
domains; the trigger's deliveries are signed with a tool of our own as Kit's page says.

```sh
openduct app check apps/kit --bar 80
openduct app test apps/kit
```
