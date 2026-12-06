# Storage: folders, servers, archives and Redis

Files that live outside a run - on a partner's SFTP server, an FTP server, in S3 or a store that speaks its API
(MinIO, Cloudflare R2, Wasabi, Backblaze B2), or in a folder of the machine OpenDuct runs on - are read into the
run's files and written from them by one step, the same way wherever they are.

| Step | What it does |
|---|---|
| **Files on a server or a folder** (`storage`) | `action`: `list` a folder (its `files`: each one's `name`, `path`, `kind` - file or folder - `size` and `modified`; `pattern: "*.csv, *.xlsx"`, `recursive: true`, `limit`), `read` a file (its result is the file, as an HTTP download's is), `write` one (`file`: a run's file, or text), `move` or `copy` one (`to`), `delete` a file or an empty folder, `make_folder`, and for S3, Azure and Google Cloud Storage `presign` - an address that gets (or, with `method: put`, puts) one object without the credential, for `expires` (1h; at most 7d) |
| **Zip and unzip** (`compress`) | `action: pack` a run's files (`files`: a file or a list) into a ZIP, gzip (one file), tar or tar.gz archive (`format`, `name`); `unpack` an archive into the run's files (`pattern` for some of them); `list` its entries. The format of an archive read comes from its own bytes |
| **Redis** (`redis`) | `get` a value (a record or a list when it was set as one), `set` one (`ttl: 1h` to keep it a while, `if_missing: true` only when there is none), `delete`, `exists`, `increment` (`by`), `push` to a list and `pop` from it (`end: left` or `right`; pushed to the end and popped from the start by default, so a list is a queue), `range` (at most 1,000 items), `expire`, `publish` to a `channel` |

```yaml
- name: inbox
  storage: { action: list, credential: partner_sftp, path: outgoing, pattern: "*.csv" }
- name: each
  for_each:
    items: '{{ steps.inbox.files }}'
    steps:
      - name: file
        storage: { action: read, credential: partner_sftp, path: '{{ item.path }}' }
      - name: rows
        extract_file: { file: '{{ steps.file }}' }
      - name: done
        storage: { action: move, credential: partner_sftp, path: '{{ item.path }}', to: 'done/{{ item.name }}' }
```

- **Where the files are:** `credential` names a server - its kind says how it is reached:
  - `sftp`: `host`, `port` (22), `username`, a `password` or a `private_key` (OpenSSH's form or PEM, Ed25519, ECDSA
    or RSA; not protected by a passphrase), `host_key`, and a `folder` paths are inside;
  - `ftp`: `host`, `port`, `username` (anonymous) and `password`, `security` - `starttls` by default (TLS is asked
    for), `tls` for a server that starts with it (port 990), `none` only when you say so - a `ca`, and a `folder`;
  - `s3`: `access_key`, `secret_key` (and `session_token`), `region` (us-east-1), `endpoint` for a store other than
    AWS, `path_style`, and a `bucket` (or the step's `bucket`) and a `prefix` every key is inside;
  - `redis`: `url` (`redis://host:6379/0`, or `rediss://` for TLS), `username` and `password`, a `ca`.
- **A folder of this machine** is named by `root`, and only the folders the installation's admin allows when
  OpenDuct starts exist: `openduct start --files-root invoices=/srv/invoices --files-root exports=/srv/exports` (or
  `OPENDUCT_FILES_ROOTS=invoices=/srv/invoices,exports=/srv/exports`). Every workspace may use every folder given, so
  give only what each of them may see. The builder offers them by name.
- **Never outside:** paths are plain names separated by `/`. `..`, a backslash and control characters are refused
  everywhere; a path from the top (`/upload/in`) only on a server whose credential names no folder. In a folder of
  this machine a link that leads out of it is refused - checked before a file is opened and again once it is open -
  a listing leaves such links out, and a delete or a move takes the link itself, never what it leads to.
- **Writes** go to a file of their own beside the one written and are renamed over it, so a reader never sees half a
  file. A write, a move or a copy that would replace a file fails, saying so, unless `overwrite: true`.
- **The server's key (SFTP):** checked every time. `host_key` pins it - the key as `ssh-keyscan` prints it, or its
  fingerprint (`SHA256:...`, as `ssh-keygen -l` shows); left empty, the key seen the first time is kept in the
  credential once the sign-in succeeds, and from then on required. A server whose key changes is refused, saying so.
  The SSH client is OpenDuct's own, on `ring`: curve25519 or P-256 key exchange, AES-GCM or ChaCha20-Poly1305, the
  strict key exchange OpenSSH offers.
- **FTP:** a server's passive answer names an address to connect to; it is not taken - the data connection goes to
  the server the control connection reached - so a server cannot send OpenDuct elsewhere.
- **This machine's own network:** a server on a private address (or one whose name leads to one) is reached only
  when the installation allows it (`--allow-private-network`), as for the HTTP step.
- **Test and Preview:** a test run reaches nothing - each step says what it would do, and a read gives an empty file
  of the name it would read, so the steps after it run as they will. A preview lists and reads for real and shows
  each write, move, delete and Redis change without doing it.
- **An agent's tools:** each of these steps is a tool an [agent](ai-agents.md) may use.
- **Limits:** a file read or written is at most 10 MiB (a run's file), a run holds at most 20 files; a list gives at
  most 10,000 entries, 8 folders deep; a copy within a folder of this machine at most 256 MiB; a step's work with a
  place at most two minutes. An archive unpacks to at most 64 MiB, each file in it at most 10 MiB - an archive that
  says, or turns out, to hold more is refused before it fills the run. A Redis value is at most 4 MiB.

## Stores and drives over their own APIs

The same step - every action, the same results, checks, limits, test and preview rules - reaches stores and drives
over their vendors' own APIs, by the credential's kind. Their requests go through the run's HTTP effects, so a store
on this machine's own network is reached only with `--allow-private-network`, as for an HTTP step; a link a vendor
gives back (a next page, an upload's address) is followed only on that vendor's own host.

| Credential | Where | Holds |
|---|---|---|
| `azure_blob` | Azure Blob Storage | `account`, its `shared_key` (signed as Azure's Shared Key) or a `sas_token`, a `container` (or the step's `bucket`), an `endpoint` for a store other than Azure's (Azurite: `http://127.0.0.1:10000/devstoreaccount1`), a `prefix` every name is inside |
| `gcs` | Google Cloud Storage (its JSON API) | a service account's `key_file` (the JSON Google gives; its JWT signed with RS256, traded for a token kept in memory until it runs out), a `bucket` (or the step's `bucket`), a `prefix` |
| `dropbox` | Dropbox | connected (**Connect**, with the install's own Dropbox app - [apps/dropbox](../../apps/dropbox/README.md)) |
| `box`, `box_token` | Box | connected (the Box app's sign-in), or a developer token from Box's console (an hour: for trying a workflow) |
| `microsoft_365` | OneDrive, a SharePoint document library | connected, as the Microsoft 365 app signs in (`Files.ReadWrite.All` reaches the sites the person may) |
| `google_drive` | Google Drive (a folder of a shared drive too, by its id) | connected, as the Google Drive app signs in |

```yaml
- name: invoice
  storage: { action: read, credential: dropbox, path: '/Invoices/{{ value.name }}' }
- name: keep
  storage: { action: write, credential: archive, path: 'invoices/{{ value.name }}', file: '{{ steps.invoice }}' }   # azure_blob
- name: plan
  storage: { action: read, credential: drive, path: Plans/Quarter, export: pdf }                    # a Google Doc
- name: library
  storage: { action: list, credential: work, drive: "site:contoso.sharepoint.com,2C712604-...,9658...", path: Contracts }
```

- **Paths** are names separated by `/`, checked as everywhere (`/Invoices/a.pdf` is `Invoices/a.pdf`); a prefix in
  the credential keeps every path inside it. Box, OneDrive and Google Drive work by ids: a path is walked name by
  name from the top - or from the folder whose id the step's (or trigger's) `folder_id` gives - and folders a write
  needs are made on the way. Dropbox takes `folder_id` too (`id:...`): paths are then inside that folder. Box matches
  names whatever their case; Google Drive lets two files have one name - a path names the one changed
  last.
- **Which drive** (Microsoft 365): `drive: me` (the person's OneDrive, by default), a drive's id, or
  `site:<a site's id>` for that site's document library.
- **Google Docs, Sheets, Slides and Drawings** hold no bytes of their own: a read exports them, as `export` says -
  `office` (Word, Excel, PowerPoint; the default), `pdf`, `text` (a sheet as CSV) or `open` (OpenDocument) - and the
  file gets its name's end (`Plan.docx`). Google exports at most 10 MB.
- **Writes** that may not replace a file are refused by the store itself where it can (Azure `If-None-Match: *`,
  Google Cloud Storage `ifGenerationMatch=0`, Dropbox's strict `add`, OneDrive's `fail`), so one written meanwhile
  is not replaced either. A delete is of a file or an empty folder, everywhere (OneDrive moves it to the recycle
  bin, Google Drive to the trash).
- **Copies** are made by the store (Azure's Copy Blob, waited for up to 30 seconds; Google's rewrite; Dropbox, Box,
  Google Drive), and in OneDrive by reading and writing the file again (Graph's own copy finishes later).
- **Presign:** Azure with the account's key (a service SAS for the one blob; a `sas_token` credential has no key to
  make one), Google Cloud Storage (V4, signed with the service account's key), at most 7 days. A put to an Azure
  address needs the header `x-ms-blob-type: BlockBlob`, which the result names.
- **Tokens:** a connected credential's token that runs out - or that the vendor no longer takes - is refreshed with
  its refresh token and kept in the credential, as an app step's is; one that cannot be is said: connect it again.
- **Limits:** as for every place; a step asks a store at most 400 times (a list of a large tree stops, saying so).

## Triggers: new files, and a Redis channel

```yaml
trigger:
  storage: { credential: partner_sftp, folder: outgoing, pattern: "*.csv", every: 5m }
  # or: root: invoices; when: new_or_changed; start: existing; max_items: 50; recursive: true; bucket: (S3)
```

A run for each new file in the folder, its `value` the file's `name`, `path`, `size`, `modified` and `change` (new
or changed): read it with a storage step. The folder is looked at every `every` (5m by default, from 10s to 1d). Its
looks are a schedule's times: in a cluster one node looks each time, and what it saw is kept with the runs it starts,
so a restart or a node's loss neither runs a file twice nor passes one by. The first look notes what is there and
runs nothing, unless `start: existing`; `when: new_or_changed` runs a file again when its size or time (S3: its ETag)
changes. A folder watched holds at most 5,000 files: move the files done into another folder. A look that fails is
said once in the workflow's history, and the next one tries again.

On Dropbox, OneDrive and Google Drive each look reads the vendor's list of changes since the last one - Dropbox's
cursor, Graph's `delta`, Drive's `changes` - rather than the whole folder; Azure, Google Cloud Storage and Box are
listed, as a server's folder is. The first look lists the folder and runs nothing (unless `start: existing`); what is
kept is each file and its version (Dropbox by path; OneDrive and Drive by id, with the folders below, since their
changes name no path), so `when: new` runs a file once and `new_or_changed` again when it changes. Files found beyond
`max_items` wait, and run first the next time. A cursor the vendor no longer takes (a Dropbox reset, Graph's 410) is
met by listing the folder again and comparing it with what was kept; a folder moved into the one watched brings its
files (`recursive: true`). `folder_id` and `drive` are the trigger's too.

```yaml
trigger:
  redis: { credential: cache, channel: "orders.*" }
```

A run for each message published on the channel (a pattern, with `*`, `?` or `[`), its `value` the message - a record
when it is JSON's - and `trigger.channel` the channel. In a cluster one node listens: the one that holds a lease the
broker keeps, taken over by another when it goes. A channel keeps nothing: what is published while no node listens -
while one takes over, or the connection is made again - is not seen; for messages that must not be lost, push them to
a list and pop it in a scheduled workflow.
