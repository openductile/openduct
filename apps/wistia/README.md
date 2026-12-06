# Wistia

Who watched your [Wistia](https://wistia.com) videos and how much: viewing events read (each with the viewer's email
when a Wistia form in the video gave it, how much they watched, and from where) or received as they happen, and the
account's videos listed - such as each prospect who watched most of a product tour handed to sales.

## Source

Written by hand from Wistia's API reference, read on 2026-12-04: Stats Events
(<https://docs.wistia.com/reference/get_stats-events>), Medias (<https://docs.wistia.com/reference/get_medias>), both
on its current API (`https://api.wistia.com/modern`, with the `X-Wistia-API-Version: 2026-11` header), and Webhooks
(<https://docs.wistia.com/docs/webhooks>). Labels and descriptions are our own words.

## Signing in

**An API token**: in Wistia, **Account Settings → API Access**, with the permissions to read detailed stats and to
read media. For the trigger, also the **webhook's secret key** (below).

## Actions

- **List viewing events** (`list_events`, the default): for one video, one viewer, or between two days - each with
  `percent_viewed` (0 to 1), the viewer's `email` when a form gave it, the video, and where they watched from; up to
  2,000. Wistia keeps events for two years.
- **List videos** (`list_medias`): newest first, or one folder's, by exact name or kind; up to 1,000.

## Triggers

- **A viewer watched, filled in a form or clicked** (`viewer_event`): each event of each delivery is a run of its
  own - `viewing_session.play`, `viewing_session.percent_watched` (`payload.percent_watched`: 25, 50, 75 or 100),
  `viewing_session.turnstile.converted` (an email given in a video's form), `viewing_session.call_to_action.converted`
  - all of them, or only the kinds given. Wistia's webhooks are set up in its own pages: in **Account Settings →
  Webhooks**, add one with the workflow's address as the POST URL, a secret key of your own (the same one in this
  credential's webhook secret), and the events wanted. Each delivery's `X-Wistia-Signature` (a SHA-256 HMAC of the
  body with that key) is checked; one not signed so is refused, and one seen before is not run again. The viewer's
  `payload.visitor.email` is there only when the same viewing session gave it in a Wistia form.

## Not done

- Uploading, changing and deleting media, folders, captions, customizations, channels, live events, and the older
  Stats API's per-video totals.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - viewing events and videos listed,
a signed delivery (one kind chosen, and all), a forged delivery refused, and a refusal in Wistia's words.

```sh
openduct app check apps/wistia --bar 80
openduct app test apps/wistia
```
