# Gmail

Mail sent from a [Gmail](https://mail.google.com) or Google Workspace address, and mail found.

## Your OAuth client at Google (made by whoever adds the credential)

1. In the [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and turn on the
   **Gmail API**.
2. **APIs & Services → OAuth consent screen**: set it up (Internal, for your own Google Workspace; External
   otherwise), with the scopes `https://www.googleapis.com/auth/gmail.send`, `https://www.googleapis.com/auth/gmail.readonly` and
   `https://www.googleapis.com/auth/gmail.compose`, and `https://www.googleapis.com/auth/gmail.modify` for the sign-in that
   sorts mail too (labels and archiving). For your own account alone, External with the app in *Testing* and yourself
   as a test user will do.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in the credential's form in OpenDuct (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret**: the credential's form asks for them.

Reading mail is a scope Google reviews before an External app may use it with anyone's account; for your own Workspace (Internal), it is used at once. To only send, give the OAuth consent screen gmail.send alone; drafts need gmail.compose.
## Connecting an account

Under Credentials, add a Gmail credential and **Connect**. Choose **Sign in with Google, to sort mail too** to also
move and label emails (the `gmail.modify` scope instead of `gmail.readonly`); a credential made with the first sign-in
keeps working for everything else.

## Actions

- **Send an email** (`send_email`): to one or more addresses, a subject and the text (plain text); a reply in its
  thread when given the thread and the Message-ID it answers (the reply added 2026-12-03, tested with a recorded
  exchange only). The subject goes on one line: a line break in it becomes a space, in a draft too. An address, a
  Message-ID or a thread's id with a line break in it is refused, and nothing is sent. A subject with letters outside
  ASCII is written as mail headers want it, in encoded words (added 2026-12-27, tested with recorded exchanges only).
- **Find emails** (`find_emails`): as Gmail searches (`from:shop@example.com newer_than:7d`); every page.
- **Read an email** (`read_email`).
- **Search emails** (`search_emails`): the newest emails a search finds, at most as many as asked (10 unless said,
  up to 50), one page: each one's id and its conversation's. Made for an agent's tool, where every page of Find
  emails would be too long (added 2026-12-08, tested with a recorded exchange only).
- **Read an email's text** (`read_email_text`): one email as a person reads it, for a model or a message: `from`,
  `to`, `subject`, `date`, `labels` and `text` - the plain-text part, or the HTML part with its tags, styles and
  scripts taken out when there is no plain one, or the snippet when there is neither - up to 20,000 characters
  (added 2026-12-08, tested with recorded exchanges only).
- **Make a label** (`make_label`): a label of your own, by its name, shown in Gmail's list and on its emails; its
  `id` and `name`. A name already taken is refused. It needs the sign-in **to sort mail too** (added 2026-12-08,
  tested with a recorded exchange only).
- **Find labels** (`find_labels`): every label, Gmail's own and yours, with its `id`, `name` and `type` (`system` or
  `user`): the ids *Move or label an email* takes, found by name (added 2026-12-08, tested with a recorded exchange
  only).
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
  500 KB, since a formula's answer is at most 1 MiB (added 2026-12-04, tested with a recorded exchange only). Line
  breaks, quotes and backslashes are left out of a file's name and type.

## Triggers

- **A new email** (`new_email`, asked every 5 minutes): each email that arrives, or that a search finds (`q`,
  as Gmail searches), read in full. The run gets `from`, `to`, `subject`, `date`, `snippet`, `labels` and the whole
  `message`. Needs the gmail.readonly permission (the sign-in asks for it).

## Tested

Run against a live test account on 2026-11-16 (a Google account): Find emails (every page) and Read an email worked.
Send (it sends mail) and the triggers are tested against recorded exchanges only.

Recorded exchanges from Google's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
