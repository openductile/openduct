# SeaTable

Rows of a [SeaTable](https://seatable.com) base - read, added, changed and removed - its tables and columns, and SQL
over the base. SeaTable Cloud, or your own server.

Written by hand from SeaTable's own API descriptions, `base_operations.yaml` and `authentication.yaml` of
<https://github.com/seatable/openapi> at commit `5fbfefb0f4b9ca1dcf8857d3a7875911ea8d8aa7` (OpenAPI 3, fetched
2026-11-28), and its API reference, <https://api.seatable.com>. The repository names no licence, so the labels and
descriptions are our own words.

## Signing in

- **A base's API token** (`seatable`): in SeaTable, the base's **⋯** menu, **Advanced**, **API tokens**: add one
  with read-write permission. A token is of one base: a credential for each base. For a server of your own, give
  its **address**; left empty, SeaTable Cloud (`https://cloud.seatable.io`) is used.

SeaTable does not take the API token on the base's own requests: it is first traded for a base token that holds for
three days (`GET /api/v2.1/dtable/app-access-token/`), and the base is asked with that. Each action here makes both
requests, the trade and then its own.

## Actions

- **Rows**: list a table's or a view's (`list_rows`, up to 1,000 at a time; `start` passes the first ones), look one
  up (`get_row`), add one (`add_row`, the default) or many (`add_rows`), change one (`update_row`) or many
  (`update_rows`), delete some (`delete_rows`). Cells are named by their columns' names.
- **Ask the base with SQL** (`run_sql`): a SELECT with `?` values; for more than 1,000 rows, or rows by a condition.
- **List tables and columns** (`list_tables`), and **the base itself** (`get_base`).

## Not done

- **Triggers.** A poll's request cannot yet be two requests (the trade, then the list), so there is no "new row"
  trigger; a schedule with **Ask the base with SQL** (`where _ctime > ...`) does the same for now. SeaTable's own
  webhooks are unsigned and set up in the base's pages.
- Reading more than one page of rows in one step (`start` reads on by hand).
- Links between rows, files and pictures in cells (uploading is in two steps to another address), comments,
  snapshots, the big data store, making and changing tables, columns and views.
- Sign-in with an account's user name and password, and the account's, team's and system's own APIs.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API descriptions with made-up values (`tests/`): each action as its two requests
(the trade with the API token, the base asked with the base token), a server of your own, the trade refused (403) and
the base refusing an SQL statement (400).

```sh
openduct app check apps/seatable --bar 80
openduct app test apps/seatable
```
