# Wekan

Boards of your own [Wekan](https://wekan.fi): their lists, swimlanes, cards and checklists read, added, changed and
removed.

Written by hand from Wekan's own REST API pages (`github.com/wekan/wekan` at `a4705f06ba6f`, `docs/API/`: REST-API,
User, Boards, Lists, Swimlanes, Cards, Checklists) and its API description (`public/api/wekan.yml`, v13.36) - MIT
licence; read 2026-11-28. The description names the paths but few of their fields, so each action holds to what the
pages show. The API reference: <https://github.com/wekan/wekan/blob/main/docs/API/REST-API.md>.

## Signing in

- **A user name and password** (a Wekan credential): the Wekan's address (`https://boards.example.com`), and the user
  name and password of an account on it. Both are case sensitive.

Wekan's API takes a token that the user name and password are traded for (`POST /users/login`). So each action asks
for a token first and then makes its own request with it (`Authorization: Bearer ...`): two requests an action, and a
new token each time (Wekan lets each run out by itself). Use https only: the password is sent as it is. Much of the
API is for a board's admins; an account that is an admin of its boards can do all of the below.

## Actions

- **Boards**: List my boards (`list_boards`), Look up a board (`get_board`), Who am I (`get_me`).
- **Lists**: `list_lists`, `get_list`, `create_list`, `delete_list`, `archive_list`, `unarchive_list`.
- **Swimlanes**: `list_swimlanes`, `create_swimlane`.
- **Cards**: List a list's cards (`list_cards`), List a swimlane's cards (`list_swimlane_cards`), Look up a card
  (`get_card`), Add a card (`create_card`, the default), Change or move a card (`update_card`), Delete a card
  (`delete_card`).
- **Checklists**: `list_checklists`, `get_checklist`, `create_checklist`, `delete_checklist`, and Tick or rename a
  checklist item (`update_checklist_item`).

A card needs its board, list and swimlane: **List a board's lists** and **List a board's swimlanes** give their ids.
Adding, changing and removing answer with the id alone; look the card up for the rest.

## Not done

- Triggers. A list of cards cannot be asked for every few minutes, because the engine has no sign-in that trades a
  name and password for a token (a poll makes one request). Wekan's outgoing webhooks are not taken either: its
  pages do not say how a delivery carries the webhook's token, so a delivery could not be told from a forged one.
- Making boards, comments, labels, members and assignees, custom fields, attachments, rules and the admin's settings:
  the description names their paths and not what they take or answer.
- What a refusal says: the pages name statuses (404 for a list that cannot be archived, 400 for a date that is not
  one) and show no refusal's words, so none of Wekan's are recorded.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Wekan's pages (`tests/`): the sign-in and what each request then sends with its token,
answers of the shapes the pages show, and a refusal by its status.

```sh
openduct app check apps/wekan --bar 80
openduct app test apps/wekan
```
