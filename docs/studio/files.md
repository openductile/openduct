# Files between steps

A file in a run is a name, a media type, a size and its bytes. Steps pass it by reference: an HTTP answer that is a
file (`steps.download.body`), a file a step made (`steps.report`), a webhook form's upload (`value.photo`) is each a
record - `{file, name, type, size}` - and only a step that needs the bytes reads them.

| Step | What it does |
|---|---|
| **Extract from a file** (`extract_file`) | Reads a file: CSV and spreadsheets (XLSX, XLS, ODS) into `rows` - the first row names the columns - with `count` and `columns` (and a spreadsheet's `sheet` and `sheets`); JSON (or JSON lines) into `data`; text, a web page, a PDF, a Word document (DOCX) or an RTF document into `text` (with a page's or a Word document's `title`, a PDF's `pages` - and with `by_page: true`, `page_texts`, each page's text, for saying which page a passage is on; with `columns: true`, a table's cells a tab apart, where the text leaves a wide gap between them, instead of a space); a calendar (ICS) into `events`; anything into `base64`. The format comes from the file's type, then its name, or from `format`. Settings: `sheet`, `header: false` (rows as lists), `delimiter` (`;`, `tab`...), `by_page`, `columns` |
| **Convert to a file** (`convert`) | Makes a file: CSV, XLSX, XLS or ODS of `rows` (records, or lists; `columns` picks them and their order - without it, every column by name, as formulas keep a record's fields; `sheet`, `delimiter`, `header`), JSON of `data`, text, HTML or RTF of `text` (a template), a PDF of `text` (a document) or of `rows` (a table), a calendar (ICS) of events (`rows`), or a file of `base64` text. `name` names it (a template; by default the step's name), `type` sets its media type |
| **File details** (`file_details`) | A file's name, type, size, extension, format and SHA-256 - and the file again, renamed (`name`) or its type changed (`type`) |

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
