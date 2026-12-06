# Mocean

Text messages (SMS) sent through [Mocean](https://moceanapi.com) - an order is ready, an appointment is tomorrow -
with their delivery status; one-time codes sent and checked; phone numbers looked up; and the account's balance and
prices.

Written by hand from Mocean's API documentation: <https://moceanapi.com/docs/> (fetched 2026-11-28; the
documentation carries no open licence, so labels and descriptions are our own words).

## Signing in

- **An API token** (`mocean`): in the Mocean dashboard, under the API account. It goes in the `Authorization`
  header as a bearer token, as the documentation shows.

## Actions

- **Send a text message** (`send_sms`, the default): to one number or up to 500 (with commas), from a sender name,
  now or at a set time; a flash message; an address for the delivery report. Gives one record for each receiver,
  with the message's id.
- **Look up a text message** (`get_message_status`): 1 delivered, 2 failed, 3 expired, 4 still pending, 5 not found.
- **Send a one-time code** (`send_verify_code`), **Check a one-time code** (`check_verify_code`).
- **Look up a phone number** (`lookup_number`): its network now and at first, and whether it was moved.
- **Look up the balance** (`get_balance`), **List prices** (`list_pricing`).

Phone numbers are written with their country code and digits only. Every request asks for a JSON answer
(`mocean-resp-format=json`); Mocean answers in XML otherwise.

## Not done

- Voice calls, WhatsApp messages and templates, one-time codes over Telegram, and sending a code again.
- Delivery reports and incoming messages: Mocean calls an address with them, but its documentation names no
  signature on those requests, so they cannot start a workflow here as the app's own trigger. Look up a text
  message asks instead.
- Signing in with an API key and secret in the request's parameters (the older way); the token is taken instead.
- Binary messages (UDH, coding) and other character sets.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the documentation's requests and answers (`tests/`), with a made-up token and numbers. The
refusal is the documentation's own ("Authorization failed").

```sh
openduct app check apps/mocean
openduct app test apps/mocean
```
