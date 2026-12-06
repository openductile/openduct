# Rallly

[Rallly](https://rallly.co) scheduling polls: polls made, listed and read, their results (yes, if need be and no for
each date or time) and participants, people invited by email, and a run for each response, close or chosen time.

## Source

Written by hand from Rallly's API reference, <https://support.rallly.co/api-reference/introduction>, with its
OpenAPI description (<https://api.rallly.co/v1/openapi>) and the authentication, errors, webhooks, events and
security pages, read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

- **API key**: the space owner, in Rallly, **Settings** → **API keys** → **Create API key** (it starts `sk_` and is
  shown once). A key reaches one space's polls. **The API and webhooks need Rallly's Pro plan**; polls made through
  the API count against a monthly quota. The API documented is Rallly's hosted one (api.rallly.co); a Rallly you run
  yourself is not covered.
- **Webhook secret** (only for the trigger): the signing secret Rallly shows once when the webhook is added.

## Actions

- **List polls** (`list_polls`): newest first, of a status (`open`, `closed`, `scheduled`, `canceled`); up to 500.
- **Get a poll** (`get_poll`): its options - `date` for a poll over whole days, `startTime` and `duration` for one
  over time slots.
- **Get a poll's results** (`get_results`): each option with `votes` (the count of each answer: `yes`, `ifNeedBe`,
  `no`), a `score` to rank them by and `isTopChoice`. Who answered what is not in it.
- **List a poll's participants** (`list_participants`): name, email (when asked for) and the spans they can make.
- **Make a poll** (`create_poll`): over days (`2027-03-01`) or time slots (`2027-03-01T09:00:00`, with a length and
  a time zone); gives its `inviteUrl`.
- **Invite someone to a poll** (`invite`): Rallly emails them a personal link (unless the space sends its own
  emails) and gives it back.

Picking the final time is done in Rallly itself: the API has no way to finalize a poll.

## Triggers

- **A poll answered, closed or scheduled** (`poll_event`): each event a Rallly webhook sends, by default
  `poll.participant.created`, `poll.closed` and `poll.scheduled` (others when named, such as
  `poll.participant.updated` or `poll.created`). Events are thin: `data.poll.id`, `data.participant.id`, and for
  `poll.scheduled` the chosen `data.event` (`start`, `end`, `allDay`); read the poll for the rest. In Rallly, as the
  space owner: **Settings** → **Webhooks** → **Add webhook**, this address, the events, then copy the signing secret
  into the credential. Each delivery's `X-Rallly-Signature` is checked over its time and body, and one older than
  five minutes or not matching runs nothing.

## Not done

- Deleting polls, and one participant read by id.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up polls - the open polls, one read, its
results and participants, a date poll and a time poll made, someone invited, a poll not found, a signed `poll.scheduled`
event and a forged one.

```sh
openduct app check apps/rallly --bar 80
openduct app test apps/rallly
```
