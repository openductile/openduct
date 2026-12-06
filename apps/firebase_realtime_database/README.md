# Firebase Realtime Database

Data in a [Firebase Realtime Database](https://firebase.google.com/docs/database), by its path: read, queried,
written, pushed to a list, changed and removed; and a workflow started for each new child under a path.

Written by hand from Google's REST reference for the Realtime Database,
<https://firebase.google.com/docs/reference/rest/database>, and its guides on signing in, reading and saving data
(`/docs/database/rest/auth`, `/retrieve-data`, `/save-data`) and on database addresses (`/docs/database/locations`) -
Creative Commons Attribution 4.0, last updated 2026-11-18, read 2026-11-28.

## Signing in

- **Sign in with Google** (OAuth 2.0): the install registers once in the
  [Google Cloud console](https://console.cloud.google.com/apis/credentials) - an OAuth client of the kind *Web
  application*, with the redirect address shown under **Settings → App sign-ins**
  (`https://<your studio>/oauth/callback`) - and enters its client ID and secret there. Each workspace then connects
  a Google account that may reach the Firebase project. The permissions asked for are the two the reference names:
  `https://www.googleapis.com/auth/firebase.database` and `https://www.googleapis.com/auth/userinfo.email`. The token
  is sent as `Authorization: Bearer ...`.

Each database has an address of its own, given with each step: `https://<name>.firebaseio.com` (us-central1) or
`https://<name>.<region>.firebasedatabase.app` (europe-west1, asia-southeast1).
Only addresses on those two domains are asked.

## Actions

- **Read a path** (`get_data`): the value or the record kept there; only its keys, if asked (`shallow`).
- **Query a path's children** (`query_children`): in the order of a child key, `$key` or `$value`, from a value, up to
  a value, equal to one, the first or last so many - each child with its key. As Google's guide says, the REST API
  gives them in no particular order.
- **Write a path** (`set_data`), **Add a child to a path** (`push_data`, the default: a new key made by Firebase),
  **Change some children of a path** (`update_data`), **Remove a path** (`delete_data`).

To order by a child key, the database's rules must index it (`.indexOn`), or Firebase refuses the query.

## Triggers

- **A new child under a path** (`new_child`), asked every 5 minutes: each child added under a path, of the last 100
  by key - what a list pushed to grows by. Children found in the same poll start in no particular order.

## Not done

- Children in their order: the engine's expressions cannot sort a record's keys, and the REST API gives a record.
- A service account's key file, Firebase ID tokens and the legacy database secrets as sign-ins.
- Streaming (server-sent events), conditional writes (ETags), priorities, server values, and the database's rules.
- What a refusal says: the reference lists the statuses and what each means (401 for a token that is not taken or a
  read the rules do not allow, 400 for a query with no index) and shows no refusal's body, so none of Firebase's
  words are recorded.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Google's reference (`tests/`): what each request sends (the whole address from the step,
both address forms), the answers the reference shows, a refusal by its status, and the poll.

```sh
openduct app check apps/firebase_realtime_database --bar 80
openduct app test apps/firebase_realtime_database
```
