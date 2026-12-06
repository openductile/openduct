# Miro

[Miro](https://miro.com), the online whiteboard: boards and what is on them - sticky notes read, added and tagged -
and new sticky notes on a board as a trigger.

## Source

Written by hand from Miro's REST API v2 reference, <https://developers.miro.com/reference>, read on 2026-12-04: Get
boards, Get items on board, Get sticky note item, Create sticky note item, Attach tag to item, Get items by tag, and
the `{status, code, message, type}` error. Labels and descriptions are our own words.

## Signing in

**An access token** (`miro`): in Miro's developer dashboard, make an app with the `boards:read` and `boards:write`
scopes, then *Install app and get OAuth token* for the team. The token reaches the team's boards the installer may
open.

## Actions

- **List boards** (`list_boards`): of a team, or with words in their names.
- **List a board's items** (`list_items`): all, or one type (`sticky_note`, `card`, `text`, `frame` ...); up to
  1,000. A sticky note's text is in `data.content`, as simple HTML.
- **Find items by tag** (`list_items_by_tag`) and **Tag an item** (`attach_tag`; the board shows it once reloaded).
- **Get a sticky note** (`get_sticky_note`) and **Add a sticky note** (`create_sticky_note`: its text, colour,
  shape, and place on the board or in a frame).

## Triggers

- **A new sticky note** (`new_sticky_note`): a board's sticky notes asked for every 5 minutes, each new one once;
  the first poll notes what is there and runs nothing.

## Not done

Cards, shapes, text, frames and connectors made or changed, tags made, boards made, copied or shared, members, and
Miro's webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, the trigger and a
refusal.

```sh
openduct app check apps/miro --bar 80
openduct app test apps/miro
```
