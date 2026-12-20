# Transistor.fm

[Transistor](https://transistor.fm) hosts podcasts: the shows and their episodes, a new episode drafted, changed
and published, and the downloads of a show or an episode day by day.

## Source

Written by hand from Transistor's API reference at <https://developers.transistor.fm/>, read on 2026-12-19: the
`x-api-key` header, `https://api.transistor.fm/v1`, JSON:API answers, pages by `pagination[page]`, and the Shows,
Episodes and Analytics resources. Labels and descriptions are our own words.

## Signing in

The API key is in Transistor's dashboard, under **Your Account**. It is sent in the `x-api-key` header.

## Actions

Every answer is Transistor's JSON:API record: `id`, `type`, and the fields in `attributes`
(`attributes.title`, `attributes.published_at`, ...).

- **List shows** (`list_shows`), **Look up a show** (`get_show`, by id or slug). List shows is what Check asks.
- **List episodes** (`list_episodes`): a show's, by status (`draft`, `scheduled`, `published`) or words.
- **Look up an episode** (`get_episode`).
- **Draft an episode** (`create_episode`): Transistor makes every new episode a draft.
- **Change an episode** (`update_episode`): only what is given changes.
- **Publish an episode** (`publish_episode`): `status` `published`, `scheduled` (with `published_at`) or `draft`.
- **A show's downloads by day** (`get_analytics`), **A show's downloads by episode** (`get_episodes_analytics`),
  **An episode's downloads by day** (`get_episode_analytics`): dates as `dd-mm-yyyy`, both or neither.

The lists follow Transistor's pages (10 records each, as Transistor gives them, up to 20 pages).

## Limits

- Transistor allows 10 requests in 10 seconds and answers 429 beyond that; the step waits and asks again.
- The reference shows no refusal's body, so a refused step says the status and whatever words Transistor sends.
- The reference writes an episode's fields as `episode[title]` and says a body may be JSON or a form; the app sends
  JSON, `{"episode": {"title": ...}}`.
- Uploading an audio file (`authorize_upload`, then a PUT of the bytes to another host), video episodes, the
  subscribers of a private podcast and webhooks are not done: give `audio_url` an address the file is at.
- Sparse fields and `include[]` are not sent: answers come whole.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (episodes over two pages) and a refusal (401, with no body since the
reference shows none), with made-up shows and episodes in the shapes of the reference's examples.

```sh
openduct app check apps/transistor_fm --bar 80
openduct app test apps/transistor_fm
```
