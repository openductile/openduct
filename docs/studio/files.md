# Files between steps

A file in a run is a name, a media type, a size and its bytes. Steps pass it by reference: an HTTP answer that is a
file (`steps.download.body`), a file a step made (`steps.report`), a webhook form's upload (`value.photo`) is each a
record - `{file, name, type, size}` - and only a step that needs the bytes reads them.

| Step | What it does |
|---|---|
| **Extract from a file** (`extract_file`) | Reads a file: CSV and spreadsheets (XLSX, XLS, ODS) into `rows` - the first row names the columns - with `count` and `columns` (and a spreadsheet's `sheet` and `sheets`); JSON (or JSON lines) into `data`; text, a web page, a PDF, a Word document (DOCX) or an RTF document into `text` (with a page's or a Word document's `title`, a PDF's `pages` - and with `by_page: true`, `page_texts`, each page's text, for saying which page a passage is on; with `columns: true`, a table's cells a tab apart, where the text leaves a wide gap between them, instead of a space); a calendar (ICS) into `events`; anything into `base64`. The format comes from the file's type, then its name, or from `format`. Settings: `sheet`, `header: false` (rows as lists), `delimiter` (`;`, `tab`...), `by_page`, `columns` |
| **Convert to a file** (`convert`) | Makes a file: CSV, XLSX, XLS or ODS of `rows` (records, or lists; `columns` picks them and their order - without it, every column by name, as formulas keep a record's fields; `sheet`, `delimiter`, `header`), JSON of `data`, text, HTML or RTF of `text` (a template), a PDF of `text` (a document) or of `rows` (a table), a calendar (ICS) of events (`rows`), or a file of `base64` text. `name` names it (a template; by default the step's name), `type` sets its media type |
| **File details** (`file_details`) | A file's name, type, size, extension, format and SHA-256 - and the file again, renamed (`name`) or its type changed (`type`) |
| **Share a file by link** (`share_file`) | A run's file at an address of its own for a while - `{url, expires_at}` - for a service that takes a file only as a URL ([below](#sharing-a-file-by-link)) |
| **Change a picture** (`picture`) | A JPEG, PNG, WebP or GIF resized, cropped or padded to a shape, turned, given a logo, converted, compressed under a number of bytes or fitted to a platform's stated limits - with where it was taken left out; or its width, height, format and whether it is transparent. See [pictures](pictures.md) |
| **Read an e-invoice** (`read_einvoice`) | An e-invoice - XRechnung, Peppol BIS, Factur-X, ZUGFeRD; XML, or a PDF that carries it - read into one shape and checked: see [e-invoices](e-invoices.md) |

In the studio, **Make a PDF** in the list of steps adds a *Convert to a file* step set to PDF (`document.pdf`),
with an invoice as its text to start from.

```yaml
- name: download
  http: { url: "https://example.com/reports/q3.xlsx" }      # an answer that is a file is one: steps.download.body
- name: orders
  extract_file: { file: '{{ steps.download.body }}', sheet: Orders } # steps.orders.rows
- name: report
  convert: { format: csv, rows: '{{ steps.orders.rows }}', columns: [id, total], name: 'q3-{{ value.day }}.csv' }
- name: send
  email: { credential: mail, to: ops@example.com, subject: Q3, text: Attached., attachments: ['{{ steps.report }}'] }
```

- **HTTP:** an answer that is a file - not text, JSON, XML or a form, or sent as an attachment - is one, named by its
  answer or its address. `response: file` makes every answer a file, `response: text` none (an answer of 400 or more
  is always text, to say why). A request sends a file as its body (`file: '{{ steps.report }}'`, with the file's type) or a
  form with files (`multipart: { title: "Q3", report: { file: '{{ steps.report }}', name: q3.csv } }`).
- **Apps:** an action whose answer is a file (`response: file` in its definition, such as Telegram's Download a file)
  gives one, as an HTTP answer does.
- **E-mail:** `attachments` - a formula giving a file or a list of files (`'{{ steps.report }}'`), or a list of them.
- **Webhooks:** a form's files (`multipart/form-data`) are kept before the delivery is answered, and each is its
  field's value (a field with several, a list).
- **Scripts** open no file - their sandbox has none. A script reads one through an extract step (as text, rows or
  `base64`), whose result it is given like every earlier step's; it makes one by giving back Base64 text that a
  convert step turns into a file.
- **In the studio:** a step's output and a run's record list the files they name - name, type and size - with a
  download for the workspace's members (always a download, never opened in the studio's page). A test run's files
  are held for that test alone; a preview reads the files a real run kept.
- **Where they are kept:** in the log, in a topic of the workspace's own with the same retention as the runs' history
  (14 days): a file goes when the runs that made it go, and every node of a cluster reads it. A record set aside in
  CatchErr longer than that names files that are gone, and its run says so.
- **Limits:** 10 MiB a file; a run makes at most 20 files and holds at most 32 MiB of them (the workflows it runs
  included); a webhook delivery brings at most 10 files and 11 MiB; an e-mail carries at most 10 files, 20 MiB in
  all; a file is read as at most 100,000 rows, and a step's result is at most 4 MiB.
- **PDF:** the text a PDF holds as text, page by page. Not the text of pictures (a scan holds none), and not a
  protected (encrypted) PDF, which is refused.
  Written, a PDF is a document laid out on A4 pages from its `text`: `#`, `##` and `###` headings, paragraphs with
  their lines kept as written (a blank line between two), `**bold**`, lists (`-`, `1.`), rules (`---`) and tables
  (`| Item | Price |`, a `|---|---:|` line under the header row, `---:` setting a column of figures right) - an
  invoice, a letter, a report. Of `rows`, it is a table (`columns` and `header` as for a spreadsheet), its header row
  again at the top of each page. A document of more than one page is numbered at each page's foot. The text is in
  Helvetica, which every PDF reader has: nothing is embedded, and the letters are those of Western European languages
  (`€ – — “ ” • …` among them); any other, as in Chinese or Arabic, shows as `?`. Pictures are not drawn.
- **Word and RTF documents:** a document's text, a paragraph a line, a table's cells a tab apart and its rows a line
  each, tabs and line breaks as written; the text Word shows - not text deleted with changes tracked, field codes,
  pictures, comments, headers, footers or footnotes. An RTF file's characters read however it writes them; text
  written as RTF keeps every character (a line a paragraph). Old Word files (`.doc`) are not read, nor is a Word
  document written: write a PDF, HTML or RTF for a person to open.
- **Spreadsheets:** an ODS file's numbers, dates, times, true or false and texts, a comment left out; rows and cells
  it repeats read as it shows them. XLS and ODS files are written as XLSX ones are - one sheet, the first row in bold
  when it names the columns, a date as its text. An XLS sheet holds at most 65,536 rows and 256 columns, and says
  so: write XLSX for more.
- **Calendars (ICS):** each event's `uid`, `summary`, `description`, `location`, `start`, `end`, `all_day`,
  `timezone`, `status`, `organizer` (and `organizer_name`), `attendees` (each `email`, `name` and `response`),
  `categories`, `url`, `recurrence` (its rule, as written: `FREQ=WEEKLY;BYDAY=MO`), `created` and `updated` - with
  `count` and the calendar's name (`calendar`). A time in a named zone is given with its offset
  (`2026-12-04T09:00:00+01:00`), one in UTC with `Z`, an all-day event's as its day (its `end` the day after, unless
  it says); a zone not known by its name keeps the time as written, the name in `timezone`. Reminders and to-dos are
  left out, and a repeating event is one event with its rule - not each time it happens.
  Written, each record is an event: `start` (a day, `2026-12-24`, for an all-day event; a time with its offset or
  `Z`; or a time on the clock of `timezone`, written in UTC), and as many of `end`, `summary`, `description`,
  `location`, `status` (tentative, confirmed or cancelled), `organizer` and `attendees` (addresses, or records with
  `email` and `name`), `categories`, `url`, `recurrence` and `uid` as it has. Without a `uid`, one is made from the
  event, the same each time, so a calendar that imports the file again updates the event instead of adding it twice.

```yaml
- name: visits
  convert: { format: ics, rows: '{{ steps.bookings.rows }}', name: visits.ics }   # summary, start, end, location
- name: letter
  convert: { format: rtf, text: '{{ "Dear " & value.name & "," }}', name: letter.rtf }
- name: sheet
  convert: { format: ods, rows: '{{ steps.bookings.rows }}', sheet: Bookings }
- name: invoice
  convert:
    format: pdf
    name: '{{ "invoice-" & value.id & ".pdf" }}'
    text: '{{ "# Invoice " & value.id & "\n\nFor **" & value.name & "**\n\n| Item | Price |\n|---|---:|\n| " & value.item & " | " & value.price & " |" }}'
- name: report
  convert: { format: pdf, rows: '{{ steps.bookings.rows }}', name: bookings.pdf }   # a table, its header on each page
- name: contract
  extract_file: { file: '{{ value.contract }}' }   # a .docx: steps.contract.text and steps.contract.title
```

## Sharing a file by link

Some services take a file only as an address they fetch it from: a social network's API that publishes a picture or a
video, a model service that reads an image or a clip from a URL. **Share a file by link** (`share_file`) gives a run's
file such an address, for a while, without a free file host and without a bucket of one's own:

```yaml
# Started by a webhook: a form with a picture (value.photo) and a caption.
- name: link
  share_file: { file: '{{ value.photo }}', expires: 1h, downloads: 3 }
- name: publish
  http:
    method: POST
    url: https://api.example.com/v1/media
    credential: social
    json: { image_url: '{{ steps.link.url }}', caption: '{{ value.caption }}' }
```

Its result: `url` (`https://flows.example.com/links/odl_.../photo.jpg`), `expires_at` (`2026-12-13T15:04:05Z`), `id`
(to revoke it), and the file's `name`, `type` and `size`. Its settings:

| Setting | |
|---|---|
| `file` | The file: a formula giving one (`'{{ value.photo }}'`, `'{{ steps.render.body }}'`) |
| `expires` | How long the address works: `1h` unless said, from `1m` to `7d` |
| `downloads` | How many times it may be fetched (1 to 1,000); none: as often as it is asked for until it expires. Counted in bytes: a video fetched in parts, as a player asks for it, takes one download, not one a part |
| `name`, `type` | The file's name (the end of the address, for a service that reads the type from it) and media type, instead of its own |
| `via` | The name of a storage credential (S3 and the stores that speak its API, Azure Blob Storage, Google Cloud Storage): the file is written to that store and the address is the store's own, presigned ([storage](storage.md)) |
| `path` | With `via`: where in the store (`posts/{{ value.id }}.jpg`); `openduct-links/<random>/<name>` unless said |

```yaml
- name: link
  share_file: { file: '{{ steps.render.body }}', via: media, expires: 6h }   # media: an S3 credential
```

- **Off unless the admin turns it on.** OpenDuct serves the file itself only when started with `--file-links`
  (`OPENDUCT_FILE_LINKS=true`) and the address it is reached at from outside: `--studio-url`, or a listener of the
  links' own with `--file-links-address` and `--file-links-url` ([security](../security.md#file-links) says why that
  is safer). Otherwise the step fails, saying how to turn links on or to name a store with `via` - which needs nothing
  from the admin.
- **The address** is `<address>/links/<token>/<name>`: the token is 256 random bits, and only its SHA-256 is kept, so
  the address is given once - to the run - and is found nowhere else. It is fetched (`GET`, `HEAD`, one byte range at
  a time) by anyone who has it, with no session. An address that does not work - expired, revoked, its downloads
  used up, never made - is answered as one that never existed: `404`. Pictures, video, audio, text and other files
  open where they are fetched; a page (HTML), a drawing (SVG), XML, scripts and PDFs are only ever saved, and nothing
  served runs a script ([security](../security.md#file-links)).
- **The run's record** says a link was made, its `id` and when it expires - its address with the token hidden
  (`/links/odl_•••/photo.jpg`). The steps after it, and a webhook's caller waiting for the run's answer, are given the
  whole address; in a cluster, a caller that waits on another node than the one that ran the run gets it hidden.
- **The file is kept until the link ends** - it expires, it is revoked, its downloads are used up - and is then taken
  from the disk, on every node, within 30 seconds. It is kept apart from the run's files, so a link outlives the
  run's history if it must; at most 1,000 links at once, and at most 1024 MiB of files between them
  (`--file-links-disk-mib`): a link beyond either is refused, saying so.
- **In a cluster** any node answers a link, whichever node made it: the file and the list of links are kept on the
  broker and replicated as everything else is, and a link's downloads are counted across all the nodes.
- **Revoke** a link from the run's record in the studio (**revoke** under the step), or with
  `DELETE /api/links/{id}`; `GET /api/links` lists a workspace's links that still work - when each was made, by
  which workflow, until when, and the downloads left - never their addresses.
- **A test run and a preview** make no link: the step gives `url: null` and `test: "not shared"`.
- **Keep nothing:** an installation that keeps no record values keeps no file for a link either. A workflow with a
  `share_file` step without `via` is refused when it is saved, and links made before are not served; turning keeping
  off deletes them all ([keep nothing](keep-nothing.md)). Through a store, the file is the customer's own and is not
  refused.
- **Through a store** the object stays in the store after its address expires: a lifecycle rule on the store's
  `openduct-links/` folder takes it away. A store does not count downloads, so `downloads` cannot be set with `via`.
- **Limits:** 10 MiB a file, as every file in a run. Each caller may ask for 240 addresses a minute, and for 20 that do
  not work; each link is fetched at most 120 times a minute on a node; a node serves 16 files at once.
