# Grist

Rows of [Grist](https://www.getgrist.com) tables - read, added, changed and removed - a document's tables and
columns, and SQL over a document. Grist's cloud, a team site, or your own server.

Written by hand from Grist's own API description, `api/grist.yml` of <https://github.com/gristlabs/grist-help> at
commit `4c97ae10672eb938db2da421cde09247a7b3d58c` (OpenAPI 3.0, fetched 2026-11-28), and its API reference,
<https://support.getgrist.com/api/>. The repository's `LICENSE.txt` is a text of its own (no standard licence is
named), so the labels and descriptions are our own words.

## Signing in

- **An API key** (`grist`): in Grist, your picture at the top right, **Profile Settings**, **API**: create a key. It
  is sent as `Authorization: Bearer` and may do what you may. The **address** is your team site
  (`https://example.getgrist.com`) or your own Grist server; left empty, personal documents' site
  (`https://docs.getgrist.com`) is used.

A document's id is under its **Settings**, **Document ID**. A table's id is its name as formulas write it
(`Orders`); a column's too.

## Actions

- **Rows**: list them, filtered and sorted (`list_records`); add one (`add_record`, the default) or many
  (`add_records`); change one (`update_record`) or many (`update_records`); find one by some of its cells and change
  it, or add it when there is none (`upsert_record`); delete some (`delete_records`).
- **Ask a document with SQL** (`run_sql`): one SELECT, with values for its `?` marks.
- **Structure**: a document's tables (`list_tables`), a table's columns (`list_columns`), a document (`get_doc`),
  the sites a key reaches (`list_orgs`) and a site's workspaces with their documents (`list_workspaces`).

A row is read as `{id, fields}`: its cells are under `fields`, by column id.

## Triggers

- **A new row** (`new_record`): the table's newest rows are asked for every 5 minutes; those not seen before start
  a run.

## Not done

- Grist's own webhooks (rows added or changed, sent as they happen): they carry no signature or secret, so this
  app polls; a plain webhook trigger can take them.
- Attachments (uploading is multipart; downloading gives a file), downloads of a document as SQLite, Excel or CSV.
- Making and changing tables and columns, documents, workspaces, sharing, snapshots, forms, service accounts.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API description with made-up values (`tests/`): each action, a team site's address
and the default one, a refusal (400), and the trigger. The description gives no example of a refusal: the recorded one
is `{error: ...}`, as Grist's server answers.

```sh
openduct app check apps/grist --bar 80
openduct app test apps/grist
```
