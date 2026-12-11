# Sonos

[Sonos](https://www.sonos.com) speakers in a home, through Sonos's cloud Control API: an announcement or chime played
over what is playing, play and pause, the volume, and the home's Sonos favorites started.

## Source

Written by hand from the Sonos Control API (cloud) reference at <https://docs.sonos.com> (read 2026-12-04) - the
OpenAPI description on each command's page and the Authorize page. Labels and descriptions are our own words.

## Signing in

1. Whoever adds the credential makes an integration: at <https://developer.sonos.com>, create a control integration,
   give it the callback address shown in the credential's form (`https://<your studio>/oauth/callback`), and type its
   client key and secret into the credential.
2. The person whose speakers they are connects under **Credentials → Connect**, signs in with their Sonos account and
   allows the integration to control them (scope `playback-control-all`).

Tokens last 24 hours; OpenDuct renews them with the refresh token.

## Actions

- **List homes** (`list_households`): the households the person can control, with their `id`.
- **List speakers** (`list_players`): each speaker's `id`, `name`, `group_id` and whether it can play an announcement
  (`audio_clip`).
- **List rooms playing together** (`list_groups`): each group's `id`, `name`, `playback_state` (PLAYING, PAUSED,
  BUFFERING, IDLE) and `player_ids`.
- **Play an announcement on a speaker** (`play_clip`): an MP3 or WAV at a web address (`url`) - or the Sonos chime -
  played over the music on one speaker, at a `volume` if given; `high_priority` interrupts another announcement. The
  music goes on afterwards. Gives the clip's `id`.
- **Play** (`play`), **Pause** (`pause`) and **Set the volume** (`set_volume`, 0 to 100) for a group.
- **List Sonos favorites** (`list_favorites`) and **Play a Sonos favorite** (`play_favorite`) on a group, in place of
  what it was playing.

Sonos refusals come back in its words, such as `ERROR_UNSUPPORTED_NAMESPACE` for a speaker that cannot play
announcements.

## Triggers

None: Sonos sends events only to the one callback address of the control integration, signed by Sonos; not done here.

## Not done

- Events, grouping speakers, a speaker's own volume and mute, playlists, cloud queues and the local (in-home) API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a home, three speakers in two
groups (one without announcements), the groups' states, a spoken announcement and the chime, play, pause, the volume,
two favorites and one started, and an announcement refused.

```sh
openduct app check apps/sonos --bar 80
openduct app test apps/sonos
```
