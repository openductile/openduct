# Web pages: read, pick out, tables, crawl, sitemaps and feeds

The **web** step does what people mean by "fetch this page" and "scrape this site": it reads a page as a person
reads it, picks fields out of it, reads its tables as rows, crawls a site, and reads sitemaps and feeds. The HTTP
step is still the one for APIs; this one is for pages.

| `action` | What it gives |
|---|---|
| `fetch` (the default) | One page: its readable `text` (Markdown, or plain text with `format: text`), `title`, `description`, `language`, `canonical`, `site_name`, `author`, `published`, `image`, the `feeds` it offers, its `links` (`url`, `text`) and `images` (`url`, `alt`) at their full addresses, and `url` (after redirects), `status`, `type`, `bytes`, `redirects`, `ms`. `html: true` adds its HTML as text, `html: file` as a run's file |
| `select` | `fields` picked out by CSS selectors, under `fields` - each the first element's text, or with `all: true` every one's; `attribute: href` an attribute instead (addresses whole); `as: markdown` or `as: html`; `fields` of its own for a record of fields inside each element matched |
| `tables` | A table's `rows`, each a record of its `columns` - named by its header - with the table's place on the page (`table`), its `caption`, the `heading` before it, `count`, `cut`, and `found` (the tables there were to choose from); `csv: true` adds it as a CSV `file`. `table: all` gives `tables`, a list of those |
| `crawl` | `pages`, each as `fetch` gives it with its `depth`, from the start address outward; `skipped` (each address passed by and why), `stopped` (`max_pages`, `time` or `size` when a limit ended it) |
| `sitemap` | `urls` (`url`, `modified`, `changes`, `priority`) a site's sitemap lists - given the site, the sitemaps its robots.txt names or its `/sitemap.xml`; a sitemap index's sitemaps read in turn, gzipped ones too - and the `sitemaps` read |
| `feed` | An RSS (2.0 and 1.0), Atom or JSON feed's `items`: `id`, `title`, `link`, `date` (an ISO time), `summary` and `content` (as text), `author`, `categories`, `enclosure`; and the feed's `title`, `link`, `description`. A page that offers a feed has its feed read |

```yaml
- name: post
  web: { url: '{{ value.url }}', max_chars: 20000 }
- name: product
  web:
    action: select
    url: https://shop.example.com/caps
    fields:
      title: h1
      price: .price
      links: { selector: a.product, attribute: href, all: true }
      cards:
        selector: .card
        all: true
        fields: { name: .name, price: .price, picture: { selector: img, attribute: src } }
- name: rates
  web: { action: tables, url: "https://example.com/rates", caption: "Exchange rates", links: true, csv: true }
  # steps.rates.rows: [{ Currency: "Euro", "Currency link": "https://example.com/eur", Rate: "0.9512" }, ...]
- name: docs
  web: { action: crawl, url: "https://docs.example.com/", depth: 2, max_pages: 50, include: ["https://docs.example.com/guide/*"] }
```

- **The readable text** is the page's main part, in the page's order: headings as Markdown's (`## How`), paragraphs,
  lists (nested ones indented), quotes, code (fenced), data tables (as Markdown tables), links and pictures at their
  full addresses. Left out: scripts, styles, frames, forms' fields, what is marked hidden, and - for the main part -
  navigation, menus, headers and footers around the content, sidebars, banners, cookie notices, share bars, comments
  and lists of related links. The main part is the page's one `<article>`, else its `<main>`, else the block whose
  paragraphs hold the most text (scored by length and commas, less what is links), with the blocks beside it that
  read as part of it. `content: all` gives everything a person sees, navigation too; `within: "#content"` the part a
  selector picks. `links: false` and `images: false` leave those lists out. Not a browser: a page that builds itself
  with scripts gives what its HTML holds.
- **Tables:** the tables to choose from are those the page shows, in its order - with `within: "#rates"` only those a
  selector picks or those inside what it picks, with `caption: "exchange rates"` only those whose caption, or the
  nearest heading before them, holds those words (in any case). `table` says which of them: a number (the first by
  default, `2` the second) or `all` (at most `max_tables`, 20 by default, 100 at most). The answer's `table` is a
  table's place among all the page's tables, as `table` counts them with no `within` or `caption`. A table's columns are named by its header: the rows of its
  `<thead>`, else the rows of `<th>` at its top, else - for a table with no `<th>` at all - its first row
  (`header: first_row` takes the first row whatever it holds, `header: none` names the columns `Column 1`,
  `Column 2` ...). Several header rows name a column together (`Population 2020`); a column with no name is named by
  its place, a name twice is told apart (`Price 2`); names are trimmed, their white space one space. A cell that
  spans columns or rows (`colspan`, `rowspan`) is under each column it covers; a cell a row leaves out is empty; the
  rows of `<thead>` come first and those of `<tfoot>` last, wherever the page writes them; a row of one cell across
  the table is its title at the top (its `caption`, when it has none) and a section's name further down (given in the
  first column). A table inside another's cell is a table of its own, its rows never mixed into the outer one's. A
  value is the text a person sees in the cell (entities read, white space one space, hidden parts left out); with
  `links: true`, each column with links has one beside it, `<name> link`, the first link of each cell at its full
  address (null where there is none). Values stay text, as the page writes them (a decimal comma, a thousands
  separator, a currency sign): `value(...)` in a formula reads one as a number. Empty rows are left out. `csv: true` keeps each table given as a run's CSV file
  (`<page>-table-<n>.csv`), its columns' names first. A table not there fails the step, saying how many there are;
  with `table: all`, none is an empty list.
- **Character sets:** a page is read in the character set its answer or its markup names (Windows-1252, Shift_JIS,
  GBK ... as browsers read them), UTF-8 otherwise. Compressed answers (gzip) are unpacked, within the limit.
- **A page the run already has:** `from: steps.download.body` (text or a run's file) reads that instead of fetching -
  for a page behind a sign-in fetched by an HTTP step with its credential; `url` then says the address its links are
  read against. `fetch`, `select`, `tables` and `feed` take it.
- **The crawl** reads one page at a time, nearest first, at most one every `rate` (1s; at least 100ms) on a host -
  longer when the site's robots.txt asks it with `Crawl-delay` (up to 30s) - to `depth` links from the start (1; at
  most 5) and `max_pages` pages (10; at most 200), within `time` (2m; at most 10m). It follows links on the start's
  site (with `www.` or without), or with `include` those whose address matches one of its patterns (`*` for any
  characters), never those that match `exclude`. Files that are not pages (PDFs, pictures, archives, scripts ...) are
  not fetched. `sitemap: true` starts from the pages the site's sitemap lists too. A page that asks not to be followed
  (`<meta name="robots" content="nofollow">`) is read and its links are not.
- **robots.txt:** honoured by every crawl unless `robots: false`: the rules for `OpenDuct` (or the first word of the
  step's `user_agent`), else those for `*`, the longest matching rule winning, as RFC 9309 says. A robots.txt that is
  not there allows everything; one that cannot be read allows nothing. **Turn it off only for a site that is yours or
  whose owner agreed**: robots.txt is how a site says what crawlers may read, and some sites' terms forbid crawling.
  `fetch` and `select` read the one page asked for, as a browser does, and do not read robots.txt.
- **Who asks:** every request names OpenDuct as its User-Agent (`OpenDuct/<version> (+<its repository>)`);
  `user_agent` names another. `headers` (fetch, select, tables, sitemap, feed) adds others - sent to the address's own site only;
  a redirect to another site gets none of them.
- **This machine's own network:** never reached unless the installation allows it (`--allow-private-network`), as
  for the HTTP step - every address checked, a name as it is resolved, and again at each redirect. Only http and
  https, never an address with a user name or password in it.
- **Test and Preview:** a test run fetches nothing: a sample page of OpenDuct's own stands in for the address asked,
  read by the same code a real page is, so the steps after it see a page's fields, a table's rows (its own table,
  whichever the step looks for), a crawl's pages, a sitemap's addresses or a feed's items - each answer marked "sample page, nothing fetched". A preview fetches for real: the
  step only reads.
- **Limits:** a page at most `max_bytes` (5MB; at most 10MB, compressed or not), each fetch at most `timeout` (30s; at
  most 2m), `max_redirects` followed (5; at most 10); a crawl's text at most 8 MiB in all; a sitemap at most
  `max_urls` addresses (1,000; at most 50,000) from at most 50 sitemaps; a feed at most `max_items` items (50; at most
  1,000); `max_chars` cuts a page's text (at a word's end); 1,000 links and 500 pictures a page; a selector at most
  1,000 characters, and its matching on one page bounded, so one made to be slow fails, saying so; a table gives at
  most `max_rows` rows (1,000; at most 50,000) and 1,000 columns, and a step's tables at most 3 MiB of rows in all
  (`cut` says when rows were left out). A page answering 400 or above fails `fetch`, `select` and `tables` unless
  `fail_on_status: false`.

**As an agent's tool.** The step is a tool as it stands; a tool without `url` is given one by the model, with a
parameter `url` of its own. Describe what the tool gives and when to use it - the model chooses by the description -
and keep its answers short with `max_chars` and `links: false`:

```yaml
tools:
  - name: read_page
    description: >-
      Reads one web page and gives its main text as Markdown, with its title and description. Use it to read an
      address the user gives or one found by another tool. Give the page's whole address, starting https://.
    web: { action: fetch, max_chars: 8000, links: false, images: false }
  - name: crawl_docs
    description: >-
      Reads up to 10 pages of the product's documentation site, from the address given, and gives each page's
      title, address and text. Use it when one page is not enough to answer.
    web: { action: crawl, depth: 1, max_pages: 10, max_chars: 3000, include: ["https://docs.example.com/*"] }
```

An agent's tool answer is cut at 16 KiB for the model: a crawl tool's `max_pages` times its `max_chars` should stay
near that.

## A feed's new items

```yaml
trigger:
  feed: { url: "https://example.com/blog/feed.xml", every: 30m }
  # or: max_items: 20 (new items a look, 50 by default); user_agent
```

A run for each new item of an RSS, Atom or JSON feed, oldest first, its `value` the item as the `feed` action gives
it (`id`, `title`, `link`, `date`, `summary`, `content`, `author`, `categories`, `enclosure`) and `value.feed` the
feed's `title`, `link` and `url`. The feed is looked at every `every` (15m by default; from 1m to 7d), asked with its
ETag and date, so an unchanged feed answers with nothing. Its looks are a schedule's times: in a cluster one node looks
each time, and what it saw is kept with the runs it starts, so a restart or a node's loss neither runs an item twice
nor passes one by. The first look notes what the feed holds and runs nothing. An item is known by its id (an RSS
`guid`, an Atom `id`), else its link; the newest 5,000 are kept. A look that fails is said once in the workflow's
history, and the next one tries again.
