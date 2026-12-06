# DocuSeal

[DocuSeal](https://www.docuseal.com), document signing: a template sent to one or more signers, with fields filled
in beforehand; each submission's progress and its signed files; and signing events as a trigger.

## Source

Written by hand from DocuSeal's API description, <https://www.docuseal.com/docs/api> (its OpenAPI document), and its
webhook pages (Submission Webhook, Form Webhook, Use webhooks), read on 2026-12-04. Labels and descriptions are our
own words.

## Signing in

**An API key** (`docuseal` for docuseal.com, `docuseal_eu` for docuseal.eu): DocuSeal's *Settings → API*. For the
trigger, the same credential's **webhook secret** (below). A DocuSeal on one's own server is not reached here.

## Actions

- **List templates** (`list_templates`): each with its signer roles and fields.
- **Send a document for signing** (`create_submission`): a template and its signers - each `{email, name, role,
  values, metadata}`, the role as the template names it, `values` the fields filled in beforehand. DocuSeal emails
  each signer their link unless `send_email` is off. Gives `submission_id` and the signers with their links.
- **Get a submission** (`get_submission`) and **List submissions** (`list_submissions`: of a template, of one
  status, or by a signer).
- **Get a submission's signed files** (`get_documents`): each file's name and download link, or all merged into one
  PDF. A workflow's `http` step downloads them.
- **Get a signer** (`get_submitter`): their status and the values they entered.

## Triggers

- **A document signed, declined or sent** (`signing_event`): the events asked for - `submission.completed` (all have
  signed; the default), `form.completed` (one signer finished), `form.declined`, `form.viewed`,
  `submission.created`, `submission.expired` and the others DocuSeal lists. Set up in DocuSeal's Webhooks page: the
  workflow's address, the events, and under *Security → Secret* the key `x-webhook-secret` with a long random value,
  the same value going in the credential's webhook secret. Each delivery's `x-webhook-secret` must match.
  (DocuSeal's HMAC signature, `X-Docuseal-Signature`, comes as `timestamp.signature`, a form a trigger here cannot
  read yet.)

## Not done

Templates made or changed (from PDF, DOCX or HTML), submissions made from PDF, DOCX or HTML, updating and archiving
submissions and signers, and DocuSeal on one's own server.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, a refusal, and the
trigger with the right secret, a wrong one and an event not asked for. DocuSeal's description shows no error body: the
refusal recorded is in the `{error}` shape it answers with.

```sh
openduct app check apps/docuseal --bar 80
openduct app test apps/docuseal
```
