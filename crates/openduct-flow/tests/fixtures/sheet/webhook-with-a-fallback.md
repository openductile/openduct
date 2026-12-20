# Handover sheet: New leads go to the CRM, or to a person when it is down

Made from the workflow's file, by rules alone: no model wrote it. It holds definitions and counts, never a value from a run.

## What it is for

A lead posted to a webhook is added to the CRM. When the CRM does not answer, sales gets the lead by e-mail instead.

It has no goal with a number, so a run that ends well says only that its steps ran.

## What starts it

- A request to its own address, with no sign-in: anyone who knows the address can start it.

## What it reads and sends

- crm: crm.example.com, naming no credential. Fields it names: value.company, value.email (looks personal).
- mail_sales: a mail server (SMTP), through the credential mail. Fields it names: value.company, value.email (looks personal), value.phone (looks personal).

A field looks personal by its name or by what the form says it is; nothing was run to find out.

## The cases it handles differently

- the where step: the run goes on only when the email is filled in; otherwise it ends there, as skipped.
- fallback: when the error from crm is filled in: mail_sales (sends an e-mail).
- kind (big company): when the company contains "Ltd": note_big (works out values).
- kind (has a phone): when `CountRows(Split(value.phone, "+")) > 1`: note_phone (works out values).
- kind (none of its cases): note_other (works out values).

## When something fails

- crm: 4 tries, 10s apart at first and longer each time; if it still fails, the run goes on without it.
- mail_sales: tried once; if it fails, the run fails.
- A failed run is kept on the workflow's failed list (CatchErr), where a person can look at it and run it again.
- No workflow is told of a failed run (`on_failure` is not set): somebody has to look.

## How it is tested

It has no kept cases: nothing proves it still works after a change.

Branches no kept case takes (untested):

- fallback: then
- kind: big company
- kind: has a phone
- kind: default

## What it relies on

- Other services: a mail server (SMTP) and crm.example.com.
- Credentials, by name: mail.

## Who looks after it

Not known from the file: the workspace's owners and where its alerts go are in the studio's settings.
