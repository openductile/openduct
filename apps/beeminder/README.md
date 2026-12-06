# Beeminder

Goals of a [Beeminder](https://www.beeminder.com) account and their datapoints: values added, changed and removed,
goals made and changed, and a workflow started for each new datapoint of a goal.

Written by hand from Beeminder's own API reference, <https://api.beeminder.com/> (its source:
`github.com/beeminder/apidocs` at `21e92e36bc15`, `source/index.html.md` and `source/includes/_errors.md`; read
2026-11-28). The repository's licence file is that of the page template it is built with (Apache-2.0) and says
nothing of the reference's own text: only the API's facts are used here, in our own words.

## Signing in

- **A personal auth token** (a Beeminder credential): your user name, and your token - signed in to Beeminder, open
  <https://www.beeminder.com/api/v1/auth_token.json> and copy it. It is sent with each request as the `auth_token`
  parameter, and reaches your own account only.

## Actions

- **Datapoints**: Add a datapoint (`create_datapoint`, the default), Add many (`create_datapoints`), List
  (`list_datapoints`), Change (`update_datapoint`), Delete (`delete_datapoint`).
- **Goals**: List goals (`list_goals`), archived ones (`list_archived_goals`), Look up a goal (`get_goal`), Add
  (`create_goal`), Change (`update_goal`), Refresh a goal's graph (`refresh_graph`), Ratchet (`ratchet_goal`), Step
  down its pledge (`stepdown_goal`) and cancel that (`cancel_stepdown`).
- **The account**: Look up my account (`get_user`), Charge myself (`create_charge`: real money, unless only tried).

A goal is named by the last part of its address: `weight` for `beeminder.com/alice/weight`. A datapoint added with a
request id of your own is safe to send again: the same one is not added twice, and one that differs changes it.
Goals are read without their long line data (`emaciated`).

## Triggers

- **A new datapoint on a goal** (`new_datapoint`), asked every 5 minutes: each datapoint added to a goal.

## Not done

- Signing in at Beeminder for other people's accounts: its OAuth gives the token in the redirect address
  (`response_type=token`), which the engine's sign-in (a code traded for a token) does not take.
- Beeminder's reminder webhooks: the reference describes no signature, so a delivery could not be told from a forged
  one.
- A goal's line (`roadall`) and tags on changing a goal, the deprecated `dial_road`, and the calls that charge at once
  (`shortcircuit`, `uncleme`).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Beeminder's reference (`tests/`): what each request sends (forms, the token in the
address), answers of the documented shapes, the poll, and refusals - one in Beeminder's own words ("newsafety cannot
exceed 5"; the reference shows the words and lists 400 among its error codes, without saying which code goes with them)
and one by its status (401).

```sh
openduct app check apps/beeminder --bar 80
openduct app test apps/beeminder
```
