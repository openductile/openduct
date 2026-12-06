# Google Drive

Files and folders in [Google Drive](https://www.google.com/drive/): found, made and shared.

## Registering this installation with Google (once, by its admin)

1. In the [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and turn on the
   **Google Drive API**.
2. **APIs & Services → OAuth consent screen**: set it up (Internal, for your own Google Workspace; External
   otherwise), with the scope `https://www.googleapis.com/auth/drive`.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in OpenDuct under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret** into **Settings → App sign-ins → Google Drive**. One OAuth client serves every
   Google app of this installation: give it each app's scope, and the same ID and secret to each.

The full Drive scope is one Google reviews before an External app may use it with anyone's account; for your own Workspace (Internal), it is used at once.
## Connecting an account

Under Credentials, add a Google Drive credential and **Connect**.

## Actions

- **Find files** (`find_files`): as Drive searches (`name contains 'invoice' and trashed = false`); every page.
- **Get a file's details** (`get_file`): its name, type, size, folders, owner, dates and link, by its id
  (Drive's `files.get`, read 2026-12-04; tested with recorded exchanges only).
- **Download a file** (`download_file`): one stored in Drive (a PDF, an image, an Office file), kept by the run as a file.
- **Export a Google Docs, Sheets or Slides file** (`export_file`): as a PDF by default, or text, CSV or an Office
  format; kept by the run as a file. Drive exports files of up to 10 MB.
- **Make a folder** (`make_folder`): in My Drive, or inside a folder.
- **Move or rename a file** (`move_file`): into another folder (out of those it was in), under a new name, or both
  (Drive's `files.update` with `addParents` / `removeParents`, read 2026-12-04; tested with recorded exchanges only).
- **Who may open a file** (`list_permissions`): every person, group, domain or link it is shared with, with their
  role - those from its folder or shared drive too; every page. Tested with a recorded exchange only (added
  2026-12-03).
- **Share a file or folder** (`share_file`): with someone, as reader, commenter or writer; Google mails them.
- **Move a file or folder to the bin** (`trash_file`): Drive keeps it there 30 days, and it can be put back. Tested
  with a recorded exchange only (added 2026-12-03).
- **Upload a file** (`upload_file`): a run's file (or text) saved in a folder or My Drive, under a name; its id and
  link given back. Two requests: the bytes, then its name and folder. Tested with a recorded exchange only (added
  2026-12-03).

## Files

The **Files on a server or a folder** step (`storage`) and its trigger take a Google Drive credential: files by
path in My Drive, or inside a folder by its id (`folder_id`; one of a shared drive's too); a Google Doc, Sheet or Slides is
exported when read (`export`); new files are read from Drive's list of changes - see [the studio's guide](../../docs/studio/storage.md#stores-and-drives-over-their-own-apis).

## Triggers

- **A new file** (`new_file`) and **A file changed** (`changed_file`), asked every 5 minutes: in the whole Drive or one
  folder (`folder_id`); the run gets the file's id, name, type, times, link, folders and size.

## Tested

Run against a live test account on 2026-11-16 (a Google account, its token renewed from the refresh token): Find files
and Make a folder worked. Share (Google mails the person) and the triggers are tested against recorded exchanges only.

Recorded exchanges from Google's documented requests and answers (`tests/`).

Triggers are tested with recorded exchanges and signed deliveries (`tests/trigger_*.yaml`), signatures made as the app documents them.
