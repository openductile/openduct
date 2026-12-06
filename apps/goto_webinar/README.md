# GoTo Webinar

Webinars in [GoTo Webinar](https://www.goto.com/webinar): scheduling them, registering people, and after each
session who attended, for how long, and what they answered and asked.

Hosts, paths and fields come from GoTo's own API description, "GoTo Webinar 2.0 REST API" (`GoToWebinarV2.yml`, as
<https://developer.goto.com/GoToWebinarV2> serves it; read 2026-11-28). It states no licence, so its wording is not
reused: the labels and descriptions here are our own. Made with `openduct app from-openapi` and finished by hand.

## Signing in

- **Sign in with GoTo** (`goto_webinar`, OAuth 2.0). The installation registers its own OAuth client once: at
  <https://developer.goto.com>, **OAuth Clients → Create a client**, with the redirect URI shown under **Settings →
  App sign-ins** (`https://<your studio>/oauth/callback`) and the scopes of **GoTo Webinar** (`collab:`) and
  **Admin** (`identity:`). GoTo shows the client secret once; enter the client id and secret under **Settings → App
  sign-ins**. Each workspace then connects its own GoTo account under Credentials.
- Every request names the organizer by key. Once connected, the key is read from GoTo's Admin API ("Get Me",
  `https://api.getgo.com/admin/rest/v1/me`, which is why `identity:` is asked for) and kept in the credential as
  `organizer_key`, with `account_key`.

## Actions

- Webinars: **List webinars** (`list_webinars`, in a span of time), **Look up a webinar** (`get_webinar`),
  **Schedule a webinar** (`create_webinar`), **Change a webinar** (`update_webinar`), **Cancel a webinar**
  (`cancel_webinar`), **Get a webinar's start link** (`get_start_url`).
- Registrants: **List a webinar's registrants** (`list_registrants`), **Look up a registrant** (`get_registrant`),
  **Register a person** (`create_registrant`), **Remove a registrant** (`delete_registrant`), **Look up a webinar's
  registration fields** (`get_registration_fields`).
- Sessions and attendance: **List a webinar's past sessions** (`list_webinar_sessions`), **List past sessions**
  (`list_sessions`), **List a session's attendees** (`list_session_attendees`), **List a webinar's attendees**
  (`list_webinar_attendees`), **Look up an attendee** (`get_attendee`), **Get a session's numbers**
  (`get_session_performance`), **List a session's polls**, **questions** and **surveys** (`list_session_polls`,
  `list_session_questions`, `list_session_surveys`).
- People on stage: **List a webinar's panelists** (`list_panelists`), **Add a panelist** (`add_panelist`), **List a
  webinar's co-organizers** (`list_coorganizers`), **Add a co-organizer** (`add_coorganizer`).
- **List a webinar's recordings** (`list_recordings`).

## Triggers

- **A new registrant** (`new_registrant`): each person who registers for one webinar, asked for every five minutes.
- **A new webinar** (`new_webinar`): each webinar newly scheduled for a time within the next year, asked for every
  fifteen minutes.

## Not done

- GoTo's webhooks (`registrant.added`, `registrant.joined`, `webinar.created`, `webinar.changed`): they need a
  secret key that is one for the whole OAuth client (making one for a workflow would replace it for every other), a
  webhook, and a user subscription, and GoTo checks the address with a GET first. The triggers poll instead.
- Left out of the description's 53 operations: audio settings, copying a webinar, webinars running now, an account's
  webinars and recordings (for admins), one attendee's poll, question and survey answers, removing or re-inviting
  panelists and co-organizers.
- The description gives a refusal's status and no wording for its body.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the description's requests and answers (`tests/`), with made-up people on reserved
domains; the recorded refusals (409 for a person registered before, and for canceling a webinar that is running) hold
the status alone. The sign-in, and reading the organizer's key once connected, are as the two descriptions say.

```sh
openduct app check apps/goto_webinar
openduct app test apps/goto_webinar
```
