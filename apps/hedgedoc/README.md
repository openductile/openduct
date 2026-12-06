# HedgeDoc

Your own [HedgeDoc](https://hedgedoc.org), the collaborative Markdown editor: a shared note's title and dates, its
whole Markdown, and its saved revisions.

## Source

Written by hand from HedgeDoc's API documentation, <https://docs.hedgedoc.org/dev/api/> (HedgeDoc 1.12), read on
2026-12-04, and its code (`lib/web/note/actions.js`, `lib/errors.js` in hedgedoc/hedgedoc) for what the answers hold
and how a refusal looks. Labels and descriptions are our own words.

## Signing in

- **Address**: your HedgeDoc's, such as `https://notes.example.com`. HedgeDoc 1 has no API tokens, so nothing else
  is sent: only notes a guest may read can be read - those whose permission is *Freely*, *Editable*, *Locked* or
  *Protected*. A note set to *Limited* or *Private* is refused with "This note is not open to guests" (HedgeDoc
  sends a guest its home page for such a note).

## Actions

Each takes the note's id or alias - the part of its address after the server (`kitchen-rota` in
`https://notes.example.com/kitchen-rota`).

- **Get a note's details** (`get_note`): `title`, `description`, `viewcount`, `createtime` and `updatetime`.
- **Read a note's Markdown** (`download_note`): the whole note as `markdown`, as **Download → Markdown** gives it.
- **List a note's revisions** (`list_revisions`): each saved revision's `time` (milliseconds since 1970, also its
  id) and `length`.

## Not done

- Making notes (`/new` answers with a redirect to the new note, not its address), the user's history (it needs a
  signed-in browser session), and HedgeDoc 2's separate API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with a made-up note - its details, its Markdown, its
revisions, a note not found, and a note not open to guests.

```sh
openduct app check apps/hedgedoc --bar 80
openduct app test apps/hedgedoc
```
