# Zoho CPaaS (formerly Zoho ZeptoMail)

Transactional email with [Zoho CPaaS](https://www.zoho.com/cpaas/) - and its text, WhatsApp and voice messages - with
the logs of what was sent, the templates and the suppression list.

**Zoho ZeptoMail is now named Zoho CPaaS**: on 2026-11-28 <https://www.zoho.com/zeptomail/> and ZeptoMail's API
reference lead to Zoho CPaaS ("ZeptoMail is now Zoho CPaaS"), whose API is at `cpaas.zoho.com`. This app is written
against that API, under the vendor's present name.

Hosts, paths and fields come from Zoho's own API description,
<https://www.zoho.com/sites/zweb/json/api/cpaas/oas.json> (Zoho CPaaS 1.1.0, OpenAPI 3.0; fetched 2026-11-28), which
<https://www.zoho.com/cpaas/help/api/api-home.html> links to, and its page on authentication. They state no licence,
so their wording is not reused: the labels and descriptions here are our own. Written by hand.

## Signing in

Zoho CPaaS takes two kinds of sign-in, each for its own part of the API. A step uses the credential of the kind its
action needs (each action's description says which).

- **An agent's API key** (`zoho_cpaas`), for sending and for the text, WhatsApp and voice logs: in Zoho CPaaS,
  **Agents → the agent → SMTP/API → API Setup**, copy the agent's key. It goes in the header
  `Authorization: Zoho-enczapikey <key>`; enter the key alone.
- **Sign in with Zoho** (`zoho_cpaas_oauth`), for the email logs, templates, suppressions, agents and domains: a
  sign-in at Zoho (OAuth 2.0). Once for the installation, its admin registers a server-based client in Zoho's API
  console (<https://api-console.zoho.com>), gives it the callback address shown under **Settings → App sign-ins**
  (`https://<your studio>/oauth/callback`), and enters its client ID and secret there. Then each workspace
  **Connects** its account under Credentials. The scopes asked for: `Zeptomail.email.READ`,
  `Zeptomail.MailTemplates.READ`, `Zeptomail.Suppressions.ALL`, `Zeptomail.MailAgents.READ`, `Zeptomail.Domains.READ`.

## Actions

- Email, with an agent's API key: **Send an email** (`send_email`), **Send an email from a template**
  (`send_template_email`), **Send a template to many, each with their own values** (`send_batch_template_emails`).
- Email, with a sign-in with Zoho: **List sent emails** (`list_email_logs`: the last 60 days), **Look up a sent
  email** (`get_email`), **List email templates** (`list_templates`), **Look up an email template** (`get_template`),
  **List suppressions** (`list_suppressions`), **Add suppressions** (`add_suppressions`), **Remove suppressions**
  (`remove_suppressions`), **List agents** (`list_agents`), **List sending domains** (`list_domains`).
- Text messages, with an agent's API key: **Send a text message** (`send_sms`), **List sent text messages**
  (`list_sms_logs`), **Look up a text message** (`get_sms`).
- WhatsApp, with an agent's API key: **Send a WhatsApp message** (`send_whatsapp`), **List sent WhatsApp messages**
  (`list_whatsapp_logs`), **Look up a WhatsApp message** (`get_whatsapp_message`).
- Voice, with an agent's API key: **Place a voice call** (`place_voice_call`), **List voice calls**
  (`list_voice_logs`).

Lists read 25 a page (the size the description shows), up to 500.

## Not done

- Accounts in Zoho's other data centres: the description names one address, `cpaas.zoho.com`, and one sign-in
  address, `accounts.zoho.com`; no others are guessed. Zoho says its new channels (text, WhatsApp, voice) are open
  only in some data centres.
- Triggers: the description has no webhooks, and says nothing of the order of the email logs, so nothing is polled.
- Attachments and inline images (and the file cache they can be uploaded to), batch emails without a template,
  writing templates, agents, domains and their keys, and changing a suppression.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API description's requests and answers (`tests/`), with made-up people on reserved
domains. The words and codes of the recorded refusals are made up in the shape the description gives.

```sh
openduct app check apps/zoho_cpaas --bar 80
openduct app test apps/zoho_cpaas
```
