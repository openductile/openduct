# Claris FileMaker

Records of a database hosted on your own FileMaker Server, through the FileMaker Data API: found with FileMaker's
own find requests, read, added, changed, duplicated and removed; its scripts run; its layouts and scripts listed.

Written by hand from the Claris FileMaker Data API Guide,
<https://help.claris.com/en/data-api-guide/content/index.html>, and its pages for each call (read 2026-11-28). Claris
publishes it under no open licence: only the API's facts are used here, in our own words.

## Signing in

- **An account name and password** (a FileMaker credential): the FileMaker Server's address
  (`https://fm.example.com`), the hosted database's name, and an account of that database whose privilege set has
  the `fmrest` extended privilege. The FileMaker Data API must be turned on on the server.

The Data API works in sessions: the account's name and password open one and give its token, and every other call
carries the token. So each action makes three requests: it opens a session (`POST .../sessions`, HTTP Basic), makes
its own request (`Authorization: Bearer ...`), and closes the session again (`DELETE .../sessions/<token>`). When the
action's own request is refused, the session is not closed by the action: FileMaker ends it by itself 15 minutes
after its last call.

## Actions

- **List a layout's records** (`list_records`): up to 100 unless a limit says otherwise, from an offset, in an order.
- **Find records** (`find_records`): find requests as in FileMaker Pro (`=Smith`, `>100`, with `omit` to leave some
  out), an order, a limit and an offset.
- **Look up a record** (`get_record`), **Add a record** (`create_record`, the default), **Change a record**
  (`update_record`: only the fields given; with a modification id, only if the record has not changed meanwhile),
  **Delete a record** (`delete_record`), **Duplicate a record** (`duplicate_record`).
- **Run a script** (`run_script`): with a parameter; gives the script's error code.
- **List layouts** (`list_layouts`), **Describe a layout** (`get_layout`), **List scripts** (`list_scripts`).

Everything goes through a layout: a record has the fields that are on it, by their names, and the related records
its portals show.

## Not done

- Signing in once and keeping the session's token: the engine has no sign-in that trades a name and password for a
  token, so each action opens and closes a session of its own. For the same reason there is no trigger (a poll makes
  one request), a list reads one page (up to the limit given), and global fields - which hold only within a session -
  are not set.
- FileMaker Cloud: its databases are reached with a Claris ID token (`Authorization: FMID ...`), which comes from
  Claris ID's own sign-in. Signing in through an OAuth identity provider (the `X-FM-Data-OAuth-*` headers) is not
  done either.
- Container fields (uploads are multipart), a script run before or after another call, date formats other than the
  default, and the server's own information (product, database names).
- What a refusal says: the guide names the statuses (401 for an account or password that is wrong, 500 with
  FileMaker's own error code and words) and shows no refusal's body, so none of FileMaker's words are recorded. An
  answer whose `messages` hold a code other than 0 fails the step with the words beside it.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the guide (`tests/`): the session opened with HTTP Basic, what each request then sends
with the token, the session closed, answers of the shapes the guide shows, and a refused sign-in by its status.

```sh
openduct app check apps/filemaker --bar 80
openduct app test apps/filemaker
```
