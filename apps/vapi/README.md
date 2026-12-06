# Vapi

[Vapi](https://vapi.ai/) runs voice assistants that answer and make phone calls. Calls listed and read with their
transcript, summary and recording; an assistant set to call someone; assistants and phone numbers listed and
changed; and a trigger for each call ended, with Vapi's end-of-call report.

## Source

Written by hand from Vapi's API reference and its OpenAPI, <https://docs.vapi.ai/api-reference> (the file at
`https://docs.vapi.ai/openapi/api-reference.json`), and the server-url pages (setting server URLs, server
authentication, events, end-of-call report), read on 2026-12-04: the private API key as a bearer token on
`https://api.vapi.ai`; `GET /call`, `GET /call/{id}`, `POST /call`; `GET /assistant`, `GET` and `PATCH
/assistant/{id}`; `GET /phone-number`; refusals as `{message, error, statusCode}`; server messages as
`{message: {type, ...}}`, signed by an HMAC credential in `x-signature` (hex HMAC-SHA256 of `{x-timestamp}.{body}`,
the time in milliseconds). Labels and descriptions are our own words.

## Signing in

**A private API key**, from Vapi's dashboard, **API Keys**. For the trigger, also the secret of an HMAC credential
(below).

## Actions

- **List calls** (`list_calls`): the newest first, of one assistant or number, between two times - status, why it
  ended, the caller, cost, summary and transcript.
- **Get a call** (`get_call`): one call in full.
- **Make a call** (`create_call`): an assistant calls a number from one of your Vapi numbers, now or no earlier than a
  time, with values for the placeholders in its script.
- **List assistants** (`list_assistants`), **Get an assistant** (`get_assistant`).
- **Change an assistant** (`update_assistant`): its name, first words, voicemail and goodbye messages, or the address
  its calls' events go to, with the credential that signs them.
- **List phone numbers** (`list_phone_numbers`).

## Triggers

- **A call ended** (`call_ended`): each `end-of-call-report` - `endedReason`, `startedAt`, `endedAt`, `cost`,
  `customer.number`, `artifact.transcript`, `analysis.summary` and `analysis.structuredData` (when the assistant has
  an analysis plan), `artifact.structuredOutputs`, and `call.id`. Other server messages are answered and run nothing.
  To set it up: in Vapi's dashboard, **Integrations → Custom Credentials**, add an **HMAC** credential (SHA256, hex,
  signature header `x-signature`, timestamp header `x-timestamp`, signed content `{timestamp}.{body}`) and copy its
  secret into this credential; set the assistant's server address to the workflow's address with that credential
  (the assistant's advanced settings, or Change an assistant), and keep `end-of-call-report` in its server messages.

Vapi's requests that wait for an answer - `assistant-request` (which assistant takes a call) and `tool-calls` (a
tool the assistant uses mid-call) - are answered by a workflow with a webhook trigger and a `respond` step.

## Not done

- Creating assistants, squads and workflows, buying numbers, files and knowledge bases, campaigns.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up calls - a day's calls, one call read, a
call made with values for its script, assistants and numbers listed, an assistant's server address changed, a refusal in
Vapi's words, a signed end-of-call report that runs, another message that does not, and a forged one refused.

```sh
openduct app check apps/vapi --bar 80
openduct app test apps/vapi
```
