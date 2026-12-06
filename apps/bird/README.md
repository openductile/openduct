# Bird

Texts, emails and WhatsApp messages, one-time codes, contacts, and checks of phone numbers and email addresses, with
[Bird](https://bird.com) - the company that was MessageBird.

Written by hand from Bird's own API description, <https://bird.com/openapi.json> (Bird API 1.0.0, OpenAPI 3.1,
fetched 2026-11-28), and its API reference, <https://bird.com/docs/api> (read 2026-11-28). The description states no
licence, so the labels and descriptions are our own words.

This is Bird's current API, on its regional hosts (`us1.platform.bird.com`, `eu1.platform.bird.com`). The older
MessageBird API (`rest.messagebird.com`) and the Bird Engagement Platform (`api.bird.com`, an `AccessKey`) are other
APIs with keys of their own, and are not this app.

## Signing in

- **An API key** (`bird`): in Bird's dashboard, the workspace's API keys give a key (`bk_us1_...` or `bk_eu1_...`),
  shown once. Give it the scopes of what the workflows do (sending texts, emails, WhatsApp; contacts; verify;
  lookup). The key's **region** is the part after `bk_`: `us1` or `eu1`. It is sent as `Authorization: Bearer`.

## Actions

- **Texts**: send one (`send_sms`, the default; with picture addresses it goes as an MMS), send one from a template
  (`send_sms_template`), look one up (`get_sms`), list them (`list_sms`).
- **Emails**: send one (`send_email`), now or at a later time; look one up (`get_email`); list them (`list_emails`);
  stop one waiting for its time (`cancel_email`).
- **WhatsApp**: a text (`send_whatsapp`), a template (`send_whatsapp_template`), a picture, document, video or sound
  by its address (`send_whatsapp_media`); look one up (`get_whatsapp`); list them (`list_whatsapp`).
- **Contacts**: add (`create_contact`), list or find (`list_contacts`), look up (`get_contact`), change
  (`update_contact`), delete (`delete_contact`).
- **One-time codes**: send one to a phone number or an email address (`send_code`), check what the person typed
  (`check_code`: a wrong code is an answer, not a refusal).
- **Checks**: what a phone number is (`lookup_phone`), whether an email address can be delivered to (`lookup_email`).
  Each check is charged, so a preview shows it and does not send it.

## Triggers

- **A text message received** (`sms_received`) and **A WhatsApp message received** (`whatsapp_received`): the
  messages people sent in, asked for every 2 minutes (newest first; only those not seen before start a run).

## Not done

- **Bird's own webhooks** (delivered, bounced, read, received as it happens). Bird signs them as Standard Webhooks:
  the signature is over `{webhook-id}.{webhook-timestamp}.{body}` with a key that is the base64-decoded part of the
  secret after `whsec_`. A trigger's signature cannot yet name another header's value in what is signed, nor decode
  its secret, so the triggers here poll.
- Attachments of an email, WhatsApp buttons, lists, locations and contact cards, groups, reactions.
- Audiences and broadcasts, sending domains, templates' authoring, voice calls, numbers, eSIM, realtime.
- Lists in a query sent once for each value (several statuses or tags at once).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API description with made-up values (`tests/`): each action, lists over two pages, a
refusal in Bird's words (422) and a key refused (401), and both triggers.

```sh
openduct app check apps/bird --bar 80
openduct app test apps/bird
```
