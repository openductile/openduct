# Jellyfin

Your own [Jellyfin](https://jellyfin.org), the free media server: films, series, episodes and music in the library,
found and read, a library scan started, and a run for each new film or episode added.

## Source

Written by hand from Jellyfin's OpenAPI description,
<https://api.jellyfin.org/openapi/jellyfin-openapi-stable.json> (Jellyfin 12.4), read on 2026-12-04: `GET /Items`,
`GET /Items/{itemId}`, `POST /Library/Refresh` and the ProblemDetails refusal. The API key is sent as
`Authorization: MediaBrowser Token="..."`, the form Jellyfin's own code reads
(`Jellyfin.Server.Implementations/Security/AuthorizationContext.cs`); the older `X-Emby-Token` header and `api_key`
address parameter are not used. Labels and descriptions are our own words.

## Signing in

- **Address**: your Jellyfin's, such as `https://media.example.com`.
- **API key**: in Jellyfin, **Dashboard** → **API Keys** → **+**, named for the workflow. A key reads the whole
  library, as an administrator does.

## Actions

- **Find in the library** (`list_items`): of the kinds given (`Movie`, `Series`, `Episode`, `MusicAlbum`, `Audio`,
  `Book`...), matching words, sorted by when they were added (newest first) or by `SortName`, `ProductionYear`,
  `PremiereDate`, `CommunityRating`, `Random`; each with `Name`, `ProductionYear`, `Type`, `DateCreated`,
  `Overview`, `Genres`, `CommunityRating`, `ProviderIds`, `Path`. Up to 500.
- **Get an item** (`get_item`): one film, series, episode or song by its id.
- **Scan the library** (`refresh_library`): starts a scan of every library, as **Scan All Libraries** does.

## Triggers

- **A new film or episode** (`new_item`): each item of the kinds given (films when empty) added to the library,
  asked for every 15 minutes, newest first. The first poll only notes what is there.

## Not done

- Users, sessions and playback, playlists and collections, images, and the webhook plugin (its payload is a template
  each server writes itself).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up films - the newest films, one read, a
scan started, an item not found, and a new film found by the trigger.

```sh
openduct app check apps/jellyfin --bar 80
openduct app test apps/jellyfin
```
