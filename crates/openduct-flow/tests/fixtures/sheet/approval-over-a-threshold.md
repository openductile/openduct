# Handover sheet: Expenses over a threshold are approved first

Made from the workflow's file, by rules alone: no model wrote it. It holds definitions and counts, never a value from a run.

## What it is for

An expense claim comes in on a form. A claim over the threshold waits for Finance to approve it in Slack; a smaller one is paid at once. The person who claimed is told by e-mail either way.

- Goal: Every claim is answered - target at least 1 claims answered.
- Result: its runs were not read for this sheet.

## What starts it

- Someone fills in its form "Claim an expense".

## What it reads and sends

- ask: Slack (send), through the credential slack. Fields it names: amount, steps.settings.channel, what.
- pay: pay.example.com, naming no credential. Fields it names: amount, email (looks personal).
- tell: a mail server (SMTP), through the credential mail. Fields it names: email (looks personal), name (looks personal).

A field looks personal by its name or by what the form says it is; nothing was run to find out.

## The cases it handles differently

- size: when the amount is over 500: ask (Slack: send), then decide (asks a person to approve, and waits); otherwise: pay (calls a web address).

## When something fails

- ask: 3 tries, 15s apart at first and longer each time; if it still fails, the run fails.
- pay: 3 tries, 30s apart at first and longer each time; if it still fails, the run fails.
- tell: tried once; if it fails, the run goes on without it.
- decide waits up to 3d for a person; after that the run goes on without an answer.
- A failed run is kept on the workflow's failed list (CatchErr), where a person can look at it and run it again.
- No workflow is told of a failed run (`on_failure` is not set): somebody has to look.

## How it is tested

Its kept cases are test runs: nothing is sent and no model is asked, so they prove its fixed steps, not a model's judgement.

- a-small-claim: not tried for this sheet

The cases were not tried for this sheet, so which branches they take is not known.

## What it relies on

- Apps: Slack (slack.com, files.slack.com).
- Other services: a mail server (SMTP) and pay.example.com.
- Credentials, by name: mail and slack.
- Settings people edit (the step settings): threshold and channel.

## Who looks after it

Not known from the file: the workspace's owners and where its alerts go are in the studio's settings.
