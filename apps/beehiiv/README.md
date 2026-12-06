# beehiiv

A beehiiv newsletter: posts drafted, read and listed with their stats; subscribers added, found and listed with where
they came from; and the addresses beehiiv tells of new posts and subscribers.

## Source

Written by hand from beehiiv's API reference (its OpenAPI description "API Reference" 1.0.0 and the webhooks
description, read 2026-12-04) and the guides Create an API Key, OAuth2 and Webhooks. Labels are our own words.

## Signing in

- **API key**: in beehiiv, **Settings** > **API** (under Workspace Settings) > **Create New API Key**. It is shown
  once. A key can be kept to some publications only; it then sees only those. Sent as a bearer token.
- **Publication id**: `pub_...`, given by **List publications**.

beehiiv also has OAuth2, but a client is registered by contacting beehiiv's support, so it is not open to every
developer; the API key is the way in here.

## Actions

- **Draft a post** (`create_post`, the default): a title, subtitle and HTML (`<style>` tags are removed by beehiiv);
  a draft unless `status` is `confirmed` (then sent or published at `scheduled_at`, or now). beehiiv makes it in the
  background and gives the id and preview address at once; reading it at once may not find it yet. **Pro and
  Enterprise plans only.**
- **Read a post** (`get_post`): title, status, web address, publish time, authors, content tags; with
  `with_stats`, its email stats (recipients, opens, clicks, open and click rates, unsubscribes) and web stats; or with
  `with_content`, its text as free readers see it on the web (`content.free.web`, HTML) - one of the two at a time,
  as the request takes one. beehiiv says making the HTML is slow.
- **List posts** (`list_posts`): newest published first, every page (up to 1,000), or only `confirmed`, `draft` or
  `archived` ones.
- **Add a subscriber** (`create_subscription`): with `utm_source`, `utm_medium`, `utm_campaign`, the welcome email
  or not, and `reactivate_existing` - only when the person asked again, since it brings back someone who left.
- **Find a subscriber by email** (`get_subscription_by_email`).
- **List subscribers** (`list_subscriptions`): newest first, every page by cursor (up to 5,000), only those made on
  one day (`creation_date`, such as `2026/12/01`) or of one status; each with where it came from.
- **List publications** (`list_publications`).
- **Add a webhook**, **List webhooks**, **Remove a webhook** (`add_webhook`, `list_webhooks`, `delete_webhook`):
  `post.sent`, `subscription.created`, `subscription.confirmed` and beehiiv's other events. Webhooks are for paid
  plans from Lite.

## Triggers

None in the app. beehiiv signs its deliveries through Svix (an id, a time and a signature over both and the body),
which an app trigger cannot check. Use a webhook trigger on an address that carries a secret of its own
(`?token=...`), registered with **Add a webhook**; or read **List posts** / **List subscribers** on a schedule.

## Not done

- Automations, segments, custom fields, tiers, polls, surveys, the ad network, referrals and bulk imports.
- OAuth2 (clients are registered by beehiiv's support).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a draft, the plan refusal in
beehiiv's error shape, a post with stats, a post with its web text, posts over two pages, a subscriber added, found by email and listed over
two cursor pages, publications, and a webhook added, listed and removed.

```sh
openduct app check apps/beehiiv --bar 80
openduct app test apps/beehiiv
```
