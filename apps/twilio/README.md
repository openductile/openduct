# Twilio

Text messages (SMS) sent and read through [Twilio](https://www.twilio.com), why one did not arrive, and the
business's registration for texting US numbers.

## Signing in

In the Twilio Console's account dashboard, copy the **Account SID** and **Auth token** into a Twilio credential.

## Actions

- **Send a text message** (`send_sms`): to a number, from one of your Twilio numbers.
- **List messages** (`list_messages`): every page; optionally only those to or from one number, or sent between two
  days. Each has its state and, when it did not arrive, Twilio's error code and message (see
  <https://www.twilio.com/docs/api/errors>; Twilio asks that these be read by people rather than relied on by a
  program).
- **List messaging services** (`list_messaging_services`): each with whether its US campaign is registered.
- **List a messaging service's US campaign registrations** (`list_campaign_registrations`): the A2P 10DLC campaign's
  state (`VERIFIED`, `IN_PROGRESS`, `FAILED` ...), use case, opt-out and help words, and the carriers' limits.
- **List US brand registrations** (`list_brand_registrations`): each brand's state (`APPROVED`, `PENDING`,
  `IN_REVIEW`, `FAILED`, `SUSPENDED` ...), its errors and its score.
- **List toll-free verifications** (`list_tollfree_verifications`): each toll-free number's verification state and
  why it was turned down.

The registration reads are on `messaging.twilio.com`, from Twilio's API description
(<https://github.com/twilio/twilio-oai>, `twilio_messaging_v1.json`, read 2026-12-07) and its pages
<https://www.twilio.com/docs/messaging/api/brand-registration-resource> and
<https://www.twilio.com/docs/messaging/api/usapptoperson-resource>.

## Triggers

- **A new message to a number** (`new_sms`), asked every minute: each text message sent to one of your numbers.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges from Twilio's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
