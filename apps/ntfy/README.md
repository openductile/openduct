# ntfy

Push notifications to phones and desktops through [ntfy](https://ntfy.sh): on ntfy.sh, or on a server of your own.
Whoever subscribes to a topic in the ntfy app gets what is sent to it.

## Source

Written by hand from ntfy's publishing documentation, <https://docs.ntfy.sh/publish/>, read on 2026-12-04 (publish as
JSON, attach a local file, the list of all parameters, authentication). Labels and descriptions are our own words.

## Signing in

- **An access token** (`ntfy`): on ntfy.sh (or your server's web app), **Account → Access tokens → Create access
  token**, and put the token (`tk_...`) in an ntfy credential; for a server of your own, give its address too.
- **A user name and password** (`ntfy_password`): a user of your own server, with its address.
- **No sign-in** (`ntfy_open`): a server of your own whose topics anyone may publish to - only its address.

On your phone, install the ntfy app and subscribe to the topic (on your server, add the server first).

## Actions

- **Send a notification** (`send`): to a topic, with a title, a priority (1 to 5), tags (an emoji's short name shows
  as the emoji), an address to open when tapped, and a picture or file by its address.
- **Send a notification with a file** (`send_file`): a run's file - a camera's snapshot, a report - put to the topic
  and shown with the notification, with a message, title, priority, tags and an address to open. On ntfy.sh a file
  may be at most 15 MB and is kept 3 hours; a server of your own sets its own limits.

## Not done

Scheduled delivery, e-mail and phone-call forwarding, action buttons, icons, and reading or subscribing to topics.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04), from ntfy's documented requests and answers, with made-up data.
