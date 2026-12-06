# Africa's Talking

[Africa's Talking](https://africastalking.com/) SMS, for reaching customers by text across Kenya, Nigeria, Uganda,
Tanzania, Rwanda, Malawi, Zambia and more: messages sent from your sender name or shortcode, the messages people send
back read (and a trigger for each), and the account's balance.

## Source

Written by hand from the vendor's own SDKs - github.com/AfricasTalkingLtd/africastalking-python
(`africastalking/Service.py`, `SMS.py`, `Application.py`), africastalking-node.js and its other SDKs, with their
tests - read on 2026-12-04, as the documentation site, <https://developers.africastalking.com/docs/sms/overview>,
could not be read by a program that day: the `apiKey` header; `https://api.africastalking.com/version1`, and
`https://api.sandbox.africastalking.com/version1` for the sandbox; `POST /messaging` as a form (`username`, `to`,
`message`, `from`, `bulkSMSMode`, `enqueue`); `GET /messaging?lastReceivedId=`; `GET /user`; refusals as plain
text. Labels and descriptions are our own words.

## Signing in

- **An app's user name and API key.** In Africa's Talking, open your team's app: its user name is in **Settings**,
  and **Settings → API Key** makes a key. A sender name (`from`) or shortcode must be approved for your app first.
- **The sandbox** (for testing; nothing reaches a phone, the sandbox's simulator shows it): the user name is
  `sandbox`, the key the sandbox app's.

## Actions

- **Send an SMS** (`send_sms`): to one number or many (with the country code, separated by commas), from your sender
  name or shortcode; each number's status (`Success`, or why not: `InvalidPhoneNumber`, `InsufficientBalance` ...),
  cost and message id. When no number took it, the step fails with each one's status.
- **List incoming messages** (`list_incoming`): messages sent to your shortcode or number, oldest first; after a
  message's id, only those that came after it.
- **Get the balance** (`get_balance`): what is left, with the currency.

## Triggers

- **An incoming message** (`new_sms`): each message sent to your shortcode or number - who sent it, its text, when
  and its `linkId` - asked for every 5 minutes.

## Not done

- Premium (subscription) messages, delivery reports and incoming messages pushed to an address (set in the
  dashboard's callback pages), airtime, voice, USSD and payments.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up numbers - a message to two numbers of
which one took it, one queued in the sandbox, one no number took, incoming messages after an id, the balance, a wrong
key refused in Africa's Talking's words, and new messages picked up by the trigger.

```sh
openduct app check apps/africas_talking --bar 80
openduct app test apps/africas_talking
```
