# Handover sheet: Orders are copied to the warehouse database every 15 minutes

Made from the workflow's file, by rules alone: no model wrote it. It holds definitions and counts, never a value from a run.

## What it is for

New orders are read from the shop's API and written to the warehouse database.

It has no goal with a number, so a run that ends well says only that its steps ran.

## What starts it

- A schedule: every 15m, counted from midnight UTC.

## What it reads and sends

- orders: shop.example.com, naming no credential. It names no field of the run.
- reserve: shop.example.com, naming no credential. Fields it names: steps.orders.body.orders.
- release: shop.example.com, naming no credential. It names no field of the run.
- write: a PostgreSQL database, through the credential warehouse. Fields it names: item.customer_email (looks personal), item.id.
- summary: a model (a model writes a summary), the model llama-3, through the credential local_model. Fields it names: steps.orders.body.note.

A field looks personal by its name or by what the form says it is; nothing was run to find out.

## The cases it handles differently

Every run takes the same steps: it has no branch and no condition.

## When something fails

- orders: 5 tries, 1m apart at first and longer each time; if it still fails, the run fails.
- reserve: tried once; if it fails, the run fails.
- write: 3 tries, 5s apart at first and longer each time; if it still fails, the run fails.
- summary: tried once; if it fails, the run goes on without it.
- If a later step fails after reserve has run, it is undone by release (calls a web address).
- A run that takes longer than 10m is stopped and fails (time spent waiting for a person is not counted).
- A failed run is kept on the workflow's failed list (CatchErr), where a person can look at it and run it again.
- Each failed run is also sent to the workflow tell-ops, which acts on it.

## How it is tested

It has no kept cases: nothing proves it still works after a change.

## What it relies on

- Models: llama-3 (credential local_model).
- Other services: a PostgreSQL database and shop.example.com.
- Credentials, by name: local_model and warehouse.
- Other workflows: tell-ops.

## Who looks after it

Not known from the file: the workspace's owners and where its alerts go are in the studio's settings.
