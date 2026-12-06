# Gmail

Mail sent from a [Gmail](https://mail.google.com) or Google Workspace address, and mail found.

## Registering this installation with Google (once, by its admin)

1. In the [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and turn on the
   **Gmail API**.
2. **APIs & Services → OAuth consent screen**: set it up (Internal, for your own Google Workspace; External
   otherwise), with the scopes `https://www.googleapis.com/auth/gmail.send`, `https://www.googleapis.com/auth/gmail.readonly` and
   `https://www.googleapis.com/auth/gmail.compose`.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in OpenDuct under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret** into **Settings → App sign-ins → Gmail**. One OAuth client serves every
   Google app of this installation: give it each app's scope, and the same ID and secret to each.

Reading mail is a scope Google reviews before an External app may use it with anyone's account; for your own Workspace (Internal), it is used at once. To only send, give the OAuth consent screen gmail.send alone; drafts need gmail.compose.
## Connecting an account

Under Credentials, add a Gmail credential and **Connect**. Choose **Sign in with Google, to sort mail too** to also
move and label emails (the `gmail.modify` scope instead of `gmail.readonly`); a credential made with the first sign-in
keeps working for everything else.

## Actions

- **Send an email** (`send_email`): to one or more addresses, a subject and the text (plain text); a reply in its
  thread when given the thread and the Message-ID it answers (the reply added 2026-12-03, tested with a recorded
  exchange only).
- **Find emails** (`find_emails`): as Gmail searches (`from:shop@example.com newer_than:7d`); every page.
- **Read an email** (`read_email`).
- **Move or label an email** (`change_labels`): labels put on and taken off by their ids - `SPAM` to move it to
  Spam, `INBOX` taken off to archive it, `STARRED`, `UNREAD`, or a label of your own (`Label_...`). It needs a
  credential made with **Sign in with Google, to sort mail too** (the `gmail.modify` scope, which reads mail as well;
  give the OAuth consent screen that scope too). Tested with recorded exchanges only (added 2026-12-04).
- **Read an attachment** (`get_attachment`): its bytes as URL-safe Base64 text, for a Convert step to make into a
  file. Tested with a recorded exchange only (added 2026-12-03).
- **Make a draft** (`create_draft`): left in Drafts, nothing sent; a reply in its thread when given the thread and the
  Message-ID it answers. It needs the gmail.compose scope: an account connected before it was added (2026-12-03) is
  connected again to make drafts. Tested with a recorded exchange only. With `attachments` - each file read by an
  Extract from a file step with `format: base64` (its `name`, `type` and `base64`), or an attachment's URL-safe `data`
  from Read an attachment - the files are attached to the draft (a multipart/mixed message); together up to about
  500 KB, since a formula's answer is at most 1 MiB (added 2026-12-04, tested with a recorded exchange only).

## Triggers

- **A new email** (`new_email`, asked every 5 minutes): each email that arrives, or that a search finds (`q`,
  as Gmail searches), read in full. The run gets `from`, `to`, `subject`, `date`, `snippet`, `labels` and the whole
  `message`. Needs the gmail.readonly permission (the sign-in asks for it).

## Tested

Run against a live test account on 2026-11-16 (a Google account): Find emails (every page) and Read an email worked.
Send (it sends mail) and the triggers are tested against recorded exchanges only.

Recorded exchanges from Google's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
