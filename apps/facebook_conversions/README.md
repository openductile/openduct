# Facebook Conversions

Sales, sign-ups, bookings and other events sent to a Meta pixel (a dataset) from your own systems - a shop's till, a
CRM, a booking tool - through Meta's Conversions API, so ads are measured on what really happened. The customer's
details are normalised and SHA-256 hashed in the step, before anything leaves. Graph API v27.0.

## Source

Written by hand from Meta's Conversions API documentation (read 2026-12-04, Graph API v27.0): Get Started, Using
the API, the parameters (Main Body, Server Event, Customer Information, Custom Data) and the End-to-End
Implementation guide (the answer's shape). Labels are our own words.

## Signing in

The way a business does for its own pixel:

- **Access token**: Events Manager > your pixel (dataset) > **Settings** > Conversions API > **Generate access
  token** (only people with developer rights in the business see the link). Or, with your own app and system user,
  Meta Business Suite > the pixel > assign it to the system user > **Generate Token**. Sent as the `access_token`
  parameter, as Meta's guide says.
- **Pixel id**: the dataset's id, in Events Manager.
- **Graph API version**: v27.0 when empty.

### Meta's App Review

None: Meta's Get Started guide says a token made either way needs no App Review and no permissions to ask for.

## Actions

- **Send an event** (`send_event`, the default): `event_name` (`Purchase`, `Lead`, `Schedule`, or one of yours),
  `action_source` (`physical_store` for a till, `website`, `system_generated`, `phone_call`, `chat`, `email`, ...),
  `event_time` (now when empty; at most 7 days ago, 62 days for `physical_store`), `event_id` (the same as the
  pixel's for the same event, so Meta keeps one), and `value`, `currency`, `order_id`, `content_ids`. Customer
  details - `email`, `phone` (with its country code), `first_name`, `last_name`, `city`, `zip`, `country`,
  `external_id` - are normalised as Meta's guide says (trimmed, small letters, a phone's digits only without leading
  zeros, no punctuation in names, no spaces in a city or postal code) and hashed with SHA-256 here; the browser's IP
  address, user agent and `_fbc`/`_fbp` cookies go as they are. `test_event_code` shows the event in Events
  Manager's **Test Events** (Meta still keeps it).
- **Send events already prepared** (`send_events`): up to 1,000 events in Meta's own shape at once; their details
  must be hashed already.

Gives `events_received`, Meta's `messages` and `fbtrace_id` (what Meta's support asks for).

## Triggers

None: the Conversions API only receives.

## Not done

- App events, offline event sets of the old kind, the Dataset Quality API and data processing options.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a sale at the till with every
detail hashed (Meta's own email example hashes as Meta's guide shows), a website lead sent to Test Events, two prepared
events, and an event too old refused.

```sh
openduct app check apps/facebook_conversions --bar 80
openduct app test apps/facebook_conversions
```
