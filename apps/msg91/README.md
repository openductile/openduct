# MSG91

Texts from approved templates, one-time codes, WhatsApp messages and emails, with [MSG91](https://msg91.com).

Written by hand from the API descriptions MSG91 publishes for each endpoint (OpenAPI 3.0.3, one file for each, at
`https://docs.msg91.com/<module>/<endpoint>.openapi.yml`, fetched 2026-11-28): `sms/send-sms`,
`sms/list-sms-templates`, `otp/sendotp`, `otp/verify-otp`, `otp/resend-otp`, `whatsapp/template-bulk`,
`whatsapp/send-message-in-text`, `whatsapp/check-whatsapp-prepaid-balance`, `email/send-email` and
`email/email-validation`. The API reference: <https://docs.msg91.com/overview>. The descriptions state no licence,
so the labels and descriptions are our own words.

## Signing in

- **An auth key** (`msg91`): in MSG91, your user name at the top right, then **Authkey**. It is sent in the
  `authkey` header. If the key is limited to some IP addresses, add the address your OpenDuct calls from.

## Actions

- **Send a text message** (`send_sms`, the default): a text from an approved SMS template (`template_id`), to one
  number (`mobiles`) or to many, each with its own values (`recipients`: a list of records with `mobiles` and the
  template's values by name). MSG91 sends texts from templates only.
- **List SMS templates** (`list_sms_templates`).
- **One-time codes**: send one (`send_code`), check what the person typed (`check_code`), send it again by a call or
  a text (`resend_code`).
- **WhatsApp**: a template to one number or several (`send_whatsapp_template`), a text within 24 hours of the
  person's last message (`send_whatsapp`), a number's prepaid balance (`whatsapp_balance`).
- **Email**: one from an email template (`send_email`), and a check of an address (`validate_email`, charged).

MSG91 answers many mistakes with `200` and `type: error` (or `hasError: true`): those fail the step in MSG91's words,
as a refusal does.

## Not done

- Triggers: MSG91 calls an address set in its own pages for delivery reports and messages received, unsigned; a
  workflow can take those with a plain webhook trigger.
- Logs and analytics (their answers are not described), templates' authoring, WhatsApp buttons, lists, catalogues,
  groups and payments, voice, campaigns, the OTP widget, Hello (the help desk).
- Attachments, copies (cc, bcc) and several groups of recipients in one email.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API descriptions with made-up values (`tests/`): each action, a refusal answered
with 200 (`type: error`), a key refused (401) and no balance (402). The descriptions give no example of a successful
answer for checking or re-sending a code, for a WhatsApp text or (beyond `request_id` and `type: success`) for sending a
code: those recorded answers follow the descriptions' schemas and the sibling endpoints' examples.

```sh
openduct app check apps/msg91 --bar 80
openduct app test apps/msg91
```
