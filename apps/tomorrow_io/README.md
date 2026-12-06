# Tomorrow.io

The weather now and the forecast by hour (about 5 days) or by day (about 6 days) for a place, a postcode or a
latitude and longitude, from [Tomorrow.io](https://www.tomorrow.io/)'s Weather API.

## Source

Written by hand from Tomorrow.io's Weather API v4 reference, read on 2026-12-04:
<https://docs.tomorrow.io/reference/weather-forecast> (`GET /v4/weather/forecast` with `location`, `timesteps` and
`units`, answered with `timelines.daily` and `timelines.hourly`), <https://docs.tomorrow.io/reference/realtime-weather>
(`GET /v4/weather/realtime`), <https://docs.tomorrow.io/reference/api-authentication> (the `apikey` query parameter)
and <https://llm-docs.tomorrow.io/error-handling> (refusals as `{code, type, message}`). Labels and descriptions are
our own words.

## Signing in

**An API key**: sign up at Tomorrow.io; the key is on your dashboard. Each plan allows so many requests an hour and a
day.

## Actions

- **Get the forecast** (`forecast`): by day (`1d`, when empty) or by hour (`1h`). Each item has its `time` and its
  `values` as Tomorrow.io names them - by day, for example, `temperatureMin`, `temperatureMax`,
  `precipitationProbabilityMax` (%), `rainAccumulationSum` and `snowAccumulationSum` (mm, or in when imperial),
  `windGustMax` and `weatherCodeMax`. A day's `time` is when that day starts, written in UTC: read its date in the
  place's own time zone (`format_time(time, "%Y-%m-%d", "America/New_York")`).
- **Get the weather now** (`weather_now`): `temperature`, `temperatureApparent`, `humidity`, `windSpeed`,
  `windGust`, `precipitationProbability`, `rainIntensity`, `snowIntensity`, `weatherCode` and more, with the place found.

A place is a latitude and longitude (`42.36,-71.05`), a town, a US ZIP code with `US` (`10001 US`) or a UK postcode.

## Triggers

None: the Weather API answers when asked. Tomorrow.io's own alerts (webhooks on its paid plans) are not done.

## Not done

- History, the weather along a route, maps, alerts and monitored locations.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up places and values - a daily forecast with
frost and rain, an hourly one in imperial units, the weather now, and a key refused in Tomorrow.io's words.io API.

```sh
openduct app check apps/tomorrow_io --bar 80
openduct app test apps/tomorrow_io
```
