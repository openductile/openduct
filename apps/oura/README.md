# Oura

A person's [Oura](https://ouraring.com) ring data, read with their consent: daily sleep, readiness and activity
scores, each night's sleep periods (heart rate, HRV, sleep stages), workouts, stress, SpO2 and more, and heart rate
through the day.

## Source

Written by hand from Oura's API v2 reference and its OpenAPI description (<https://cloud.ouraring.com/v2/docs>,
version 1.43, read 2026-12-04) and its Authentication page (<https://cloud.ouraring.com/docs/authentication>). Labels
and descriptions are our own words.

## Signing in

Oura takes only OAuth 2.0 (personal access tokens ended in December 2025):

1. Whoever adds the credential makes an app: at <https://cloud.ouraring.com/oauth/applications>, create an API
   application with the callback address shown in the credential's form (`https://<your studio>/oauth/callback`), and
   type its client ID and secret into the credential.
2. The person whose ring it is connects under **Credentials → Connect**, signs in at Oura and chooses which data to
   share. The app asks for `daily`, `heartrate`, `workout`, `tag`, `session` and `spo2` - never `email` or
   `personal`.

An application has up to 10 people before Oura approves it. Oura gives a new refresh token each time one is used;
OpenDuct keeps the new one. Every request names OpenDuct as its User-Agent, as Oura asks.

## Actions

- **List daily scores, sleep or workouts** (`list_data`): one `kind` between `start_date` and `end_date` (YYYY-MM-DD): `daily_sleep` (`score`, `contributors`), `daily_readiness` (`score`, `contributors`,
  `temperature_deviation`), `daily_activity` (`score`, `steps`, `active_calories`), `sleep` (each period: `type` such
  as `long_sleep`, `lowest_heart_rate`, `average_heart_rate`, `average_hrv`, `total_sleep_duration` and the stages in
  seconds, `efficiency`), `workout`, `daily_stress`, `daily_spo2`, `daily_resilience`, `daily_cardiovascular_age`,
  `session`, `tag`, `enhanced_tag`, `vO2_max`, `sleep_time`, `rest_mode_period`. Every page.
- **Heart rate through the day** (`list_heart_rate`): samples (`bpm`, `source`, `timestamp`) between two times.

A 403 means the person did not share that kind of data, or their Oura membership has ended.

## Triggers

None yet. Oura's webhooks are subscribed once for the whole API application (with its client ID and secret), not
for one person's credential; read the data on a schedule instead - sleep arrives once the person opens the Oura app.

## Not done

- Webhook subscriptions, the person's email and personal details (age, weight, height), ring configuration and
  battery level.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a sleep score, a readiness score,
two sleep periods over two pages, heart rate samples, a date Oura cannot read, and data not shared.

```sh
openduct app check apps/oura --bar 80
openduct app test apps/oura
```
