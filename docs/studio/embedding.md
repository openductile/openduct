# Embedding the studio in your site

A site of your own (a customer portal, an intranet) can show the studio inside one of its pages, already signed in as
the person using it. The person never sees a sign-in form, and only the sites the workspace names can frame it.

## How it works

1. **An admin names the sites**: Settings, Embedding. Each one is an address such as `https://portal.example.com`
   (https, no path; `http://localhost` is allowed for trying it out). Up to 20. The admin also sets how long a frame
   stays signed in (8 hours unless changed, 5 minutes to 24 hours).
2. **The site's server asks for a frame**, never the browser, using an API token of the workspace: an admin's
   token, or one made with only the **Embedding** scope (Settings, API tokens, "Only some parts of the API").

   ```sh
   curl -sX POST https://flows.example.com/api/embed/sessions \
     -H "Authorization: Bearer $OPENDUCT_TOKEN" -H 'content-type: application/json' \
     -d '{"email": "member@example.com", "site": "https://portal.example.com", "open": "/workflows", "role": "viewer"}'
   # {"url": "/embed/eyJr...", "expires_in": 60, "role": "viewer"}
   ```

   - `email`: a member of the workspace, signed in as themselves.
   - `site`: the page's site, one the workspace names.
   - `open`: the studio's page to show, `/` unless set: `/workflows`, `/workflows/<id>`, `/runs`, or a workflow's
     form page (`/forms/...`).
   - `role`: optional, at most the member's own role and the token's.
3. **The page frames the address it got back** within the minute:

   ```html
   <iframe src="https://flows.example.com/embed/eyJr..." style="width: 100%; height: 80vh; border: 0"></iframe>
   ```

   The address works once (on any node of a cluster). It becomes a signed-in session for that frame and opens the
   page asked for.

## What a frame can do

- It reaches its own workspace only, at the role given. It can do whatever that role allows there, and its
  changes carry the session's token like any page of the studio.
- It never changes the person's account (password, sign-out, new workspaces) and has no Sign out button. The site
  ends it by asking for no new frame.
- Its pages say only that site may frame them (`Content-Security-Policy: frame-ancestors https://portal.example.com`).
  Every other answer of the studio still refuses to be framed by any site.
- What a person changes in a frame goes into the [audit log](audit-log.md) as that person, with the site that framed
  it.
- It ends when its time is up, when the person's sessions end (a new password, signing out everywhere), when they
  leave the workspace, or when an admin stops naming the site.

The frame's session is a cookie of its own (`openduct_embed`: `Secure`, `SameSite=None`, `Partitioned`), kept apart
for that site by browsers that partition cookies. So the studio must be reached over HTTPS, except on `localhost`.
A browser that refuses every cookie in frames (some private modes) shows the studio's page signed out.

A workflow's chat page is embedded on its own: its trigger names the sites that may frame it and no sign-in is
needed ([the chat](chat.md)).

## Requests

| Request | Who | What it does |
|---|---|---|
| `GET /api/embed` | admin | The sites and how long a frame lasts |
| `PUT /api/embed` | admin | Set them: `{"sites": [...], "minutes": 480}` |
| `POST /api/embed/sessions` | API token: an admin's, or with the `embedding` scope | A frame's one-time address |
| `GET /embed/<code>` | the frame | Signs the frame in and opens its page |
