# Plivo

Texts, picture messages and WhatsApp messages, phone calls, one-time codes and phone numbers, with
[Plivo](https://www.plivo.com).

Written by hand from Plivo's API reference, <https://plivo.com/docs> (read 2026-11-28): the Messaging API overview and
the Messages, Calls, Phone Numbers, Account Phone Numbers, Verify Session and Account pages. Plivo publishes no API
description file; its documentation states no licence, so the labels and descriptions are our own words.

## Signing in

- **An Auth ID and Auth Token** (`plivo`): both are on the home page of the [Plivo console](https://cx.plivo.com/home).
  They are sent as HTTP basic sign-in, and the Auth ID is part of every address.

## Actions

- **Messages**: a text (`send_sms`, the default; to several numbers with `<` between them, from a number, a sender
  name or a Powerpack), a picture message (`send_mms`), a WhatsApp text or picture (`send_whatsapp`), a WhatsApp
  template (`send_whatsapp_template`), look one up (`get_message`), list them (`list_messages`).
- **Calls**: make one (`make_call`: the answer address gives Plivo the call's instructions as Plivo XML), look one up
  (`get_call`), list finished ones (`list_calls`), end one (`hang_up_call`).
- **Phone numbers**: the account's (`list_numbers`, `get_number`), and those free to rent (`search_numbers`).
- **One-time codes**: send one by text or call (`send_code`), check what the person typed (`check_code`; a wrong code
  is refused in Plivo's words), see how it fared (`get_code_session`).
- **The account** (`get_account`): its name and the credit left.

Lists are read 20 at a time (the most Plivo gives), up to 500.

## Triggers

- **A message received** (`message_received`): asked for every 2 minutes. Plivo's list takes a time without a time
  zone, so each poll asks for the last day's received messages; only those not seen before start a run.

## Not done

- **Plivo's own calls to an address** (a message received or delivered as it happens, a call's events). Plivo signs
  them over the address, the form's fields in order and a nonce from another header (`X-Plivo-Signature-V3`); a
  trigger's signature cannot yet be made of those, so the trigger here polls.
- Renting and giving back a number, changing a number's application, Powerpacks, 10DLC and toll-free registration.
- A call's recording, playing sound, speaking and digits; conferences; WhatsApp buttons, lists and locations.
- Media uploaded to Plivo (multipart).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API reference with made-up values (`tests/`): each action, a list over two pages, a
refusal in Plivo's words (400), and the trigger.

```sh
openduct app check apps/plivo --bar 80
openduct app test apps/plivo
```
